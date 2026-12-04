// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fmt;
use std::io;
use std::num::{NonZeroU64, NonZeroUsize};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axlauncher_download_spi::DEFAULT_CONCURRENCY;
use axlauncher_network_spi::{
    ByteRange, DownloadBody, DownloadEtag, DownloadProtocol, DownloadRepresentation,
    DownloadResponse, FetchError, Network, RangeRequest, ResponseRange,
};
use bytes::Bytes;
use url::Origin;

use crate::connections::{ConnectionLease, Connections, Lane};
use crate::resources::{BUFFER_BYTES, Bandwidth, Lease, Quota};
use crate::retry::{Attempts, Cooldowns, origin_throttle};
use crate::stage::Stage;
use crate::weighted::{FileShare, ShareLease};

mod segment;
mod small_asset;
pub(crate) use segment::{CopyResult, SegmentActivity};
pub(crate) use small_asset::SmallAsset;

/// Duplicate small-asset requests that may run at once across all files.
const HEDGE_LIMIT: usize = 32;

pub(crate) struct TransferResources {
    connections: Connections,
    asset_requests: Quota,
    hedges: Quota,
    buffers: Quota,
    bandwidth: Bandwidth,
    bytes_received: AtomicU64,
    cooldowns: Cooldowns,
}

impl TransferResources {
    pub(crate) fn new(
        connections: NonZeroUsize,
        buffer_bytes: NonZeroUsize,
        rate: Option<NonZeroU64>,
    ) -> Self {
        let slots = (buffer_bytes.get() / BUFFER_BYTES).max(1);
        Self {
            connections: Connections::new(connections),
            asset_requests: Quota::new(
                NonZeroUsize::new(DEFAULT_CONCURRENCY).unwrap_or(NonZeroUsize::MIN),
            ),
            hedges: Quota::new(NonZeroUsize::new(HEDGE_LIMIT).unwrap_or(NonZeroUsize::MIN)),
            buffers: Quota::new(NonZeroUsize::new(slots).unwrap()),
            bandwidth: Bandwidth::new(rate),
            bytes_received: AtomicU64::new(0),
            cooldowns: Cooldowns::default(),
        }
    }

    pub(crate) fn connection_usage(&self) -> (usize, usize) {
        self.connections.usage()
    }
    pub(crate) fn set_connection_limit(&self, limit: NonZeroUsize) {
        self.connections.set_limit(limit);
    }
    pub(crate) fn set_speed_limit(&self, limit: Option<NonZeroU64>) {
        self.bandwidth.set_limit(limit);
    }
    pub(crate) fn bytes_received(&self) -> u64 {
        self.bytes_received.load(Ordering::Relaxed)
    }
    pub(crate) fn cooldown(&self, origin: &Origin, grace: Duration) -> Option<(u16, Duration)> {
        self.cooldowns.remaining(origin, grace)
    }
}

pub(crate) struct Transfer<'a, Net> {
    pub(crate) resources: &'a TransferResources,
    pub(crate) protocol: DownloadProtocol,
    pub(crate) network: &'a Net,
    pub(crate) source: &'a str,
    pub(crate) origin: &'a Origin,
    pub(crate) attempts: &'a Attempts,
    pub(crate) host: &'a Quota,
    pub(crate) share: Option<&'a FileShare<'a>>,
    pub(crate) asset: bool,
    pub(crate) lane: Lane,
}

#[derive(Debug)]
pub(crate) enum TransferError {
    Open(FetchError),
    Body(FetchError),
    Disk(io::Error),
    Invalid(String),
    IntegrityMismatch(String),
    RangeUnavailable,
    CoolingDown(u16),
    RetryWaitExceeded,
    RecoveryExhausted,
    RangeRecoveryExhausted(Box<TransferError>),
    RangeWaitExceeded(Box<TransferError>),
}

impl From<io::Error> for TransferError {
    fn from(error: io::Error) -> Self {
        Self::Disk(error)
    }
}

impl TransferError {
    pub(crate) fn retryable(&self) -> bool {
        matches!(
            self,
            Self::Open(FetchError::Retryable(_) | FetchError::HttpRetryable { .. })
                | Self::Body(FetchError::Retryable(_))
        )
    }

    pub(crate) fn retry_hint(&self) -> Option<Duration> {
        match self {
            Self::Open(FetchError::HttpRetryable { retry_after, .. }) => *retry_after,
            _ => None,
        }
    }

    pub(crate) fn origin_throttle(&self) -> bool {
        self.throttle_status().is_some()
    }

    pub(crate) fn throttle_status(&self) -> Option<u16> {
        match self {
            Self::CoolingDown(status) => Some(*status),
            Self::Open(error) => origin_throttle(error).map(|(status, _)| status),
            _ => None,
        }
    }
}

impl fmt::Display for TransferError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // Rejection bodies can contain credentials or signed URLs from the server.
            Self::Open(FetchError::Rejected { status, .. }) => {
                write!(formatter, "opening download: HTTP {status}")
            }
            Self::Open(error) => write!(formatter, "opening download: {error}"),
            Self::Body(error) => write!(formatter, "reading download body: {error}"),
            Self::Invalid(reason) | Self::IntegrityMismatch(reason) => formatter.write_str(reason),
            Self::Disk(error) => write!(formatter, "cannot write download: {error}"),
            Self::RangeUnavailable => formatter.write_str("source did not honor the byte range"),
            Self::CoolingDown(status) => write!(formatter, "HTTP {status}: origin is cooling down"),
            Self::RetryWaitExceeded => formatter.write_str("retry delay exceeds the wait budget"),
            Self::RecoveryExhausted => formatter.write_str("retry budget exhausted"),
            Self::RangeRecoveryExhausted(error) => {
                write!(formatter, "retry budget exhausted: {error}")
            }
            Self::RangeWaitExceeded(error) => write!(
                formatter,
                "range recovery exceeded the wait budget: {error}"
            ),
        }
    }
}

pub(crate) struct Connection<'a, Body> {
    pub(crate) response: DownloadResponse<Body>,
    // Closes the response body before admitting another request.
    _admission: Admission<'a>,
}

/// The connection capacity one request holds from dispatch until its body closes.
pub(crate) struct Admission<'a> {
    _host: Lease,
    _global: ConnectionLease<'a>,
    _asset: Option<Lease>,
    _share: Option<ShareLease<'a>>,
}

impl<Net: Network> Transfer<'_, Net> {
    pub(crate) async fn whole(
        &self,
        mut connection: Connection<'_, impl DownloadBody>,
        stage: &Stage,
    ) -> Result<(), TransferError> {
        if connection.response.range.is_some() {
            return Err(TransferError::Invalid(
                "unsolicited partial download".into(),
            ));
        }
        if let Some(share) = self.share {
            share.set_remaining(None);
        }
        let activity = SegmentActivity::whole();
        self.copy_body(&mut connection.response.body, stage, &activity, false)
            .await
    }

    pub(crate) async fn open_whole(
        &self,
        stage: &Stage,
        recovery: bool,
    ) -> Result<(), TransferError> {
        if let Some(share) = self.share {
            share.set_remaining(None);
            share.set_width(1);
        }
        let connection = self.open(None, recovery, None).await?;
        self.whole(connection, stage).await
    }

    async fn open(
        &self,
        range: Option<RangeRequest<'_>>,
        recovery: bool,
        activity: Option<&SegmentActivity>,
    ) -> Result<Connection<'_, impl DownloadBody>, TransferError> {
        let admission = self.admit(recovery, activity).await?;
        self.dispatch(admission, range).await
    }

    /// Waits for every quota the request needs and charges its retry budget.
    pub(crate) async fn admit(
        &self,
        recovery: bool,
        activity: Option<&SegmentActivity>,
    ) -> Result<Admission<'_>, TransferError> {
        self.check_cooldown()?;
        let share = match self.share {
            Some(share) => Some(share.acquire().await),
            None => None,
        };
        let host = self.host.acquire().await;
        let asset = if self.asset {
            Some(self.resources.asset_requests.acquire().await)
        } else {
            None
        };
        let global = self.resources.connections.acquire(self.lane).await;
        self.check_cooldown()?;
        if recovery && !self.attempts.dispatch_recovery() {
            return Err(TransferError::RecoveryExhausted);
        }
        self.attempts.record_request();
        if let Some(activity) = activity {
            activity.mark_dispatched();
        }
        Ok(Admission {
            _host: host,
            _global: global,
            _asset: asset,
            _share: share,
        })
    }

    pub(crate) async fn dispatch<'s>(
        &'s self,
        admission: Admission<'s>,
        range: Option<RangeRequest<'_>>,
    ) -> Result<Connection<'s, impl DownloadBody>, TransferError> {
        let response = self
            .network
            .open_download(self.source, self.protocol, range)
            .await
            .map_err(|error| {
                self.resources
                    .cooldowns
                    .observe(self.origin, &error, self.attempts);
                TransferError::Open(error)
            })?;
        Ok(Connection {
            response,
            _admission: admission,
        })
    }

    fn check_cooldown(&self) -> Result<(), TransferError> {
        if let Some((status, _)) = self.resources.cooldown(self.origin, Duration::ZERO) {
            return Err(TransferError::CoolingDown(status));
        }
        Ok(())
    }

    pub(crate) async fn open_for_range(
        &self,
        range: ByteRange,
        tag: Option<&[u8]>,
        recovery: bool,
        activity: Option<&SegmentActivity>,
    ) -> Result<Connection<'_, impl DownloadBody>, TransferError> {
        self.open(
            Some(RangeRequest {
                interval: range,
                if_range: tag,
            }),
            recovery,
            activity,
        )
        .await
        .map_err(|error| match error {
            TransferError::Open(FetchError::Rejected {
                status: 206 | 416, ..
            }) => TransferError::RangeUnavailable,
            other => other,
        })
    }

    pub(crate) async fn segment<Body: DownloadBody>(
        &self,
        stage: &Stage,
        total: u64,
        validator: Option<&RangeValidator>,
        recovery: bool,
        activity: &SegmentActivity,
        initial: Option<Connection<'_, Body>>,
    ) -> Result<(), TransferError> {
        let interval = activity.request();
        let expected = ResponseRange { interval, total };
        if let Some(connection) = initial {
            return self
                .copy_segment(stage, expected, validator, activity, connection)
                .await;
        }
        let tag = validator.map(RangeValidator::tag);
        let connection = self
            .open_for_range(interval, tag, recovery, Some(activity))
            .await?;
        self.copy_segment(stage, expected, validator, activity, connection)
            .await
    }

    async fn copy_segment(
        &self,
        stage: &Stage,
        expected: ResponseRange,
        validator: Option<&RangeValidator>,
        activity: &SegmentActivity,
        mut connection: Connection<'_, impl DownloadBody>,
    ) -> Result<(), TransferError> {
        let response = &mut connection.response;
        if response.range != Some(expected)
            || !validator
                .is_none_or(|validator| validator.matches(response.representation.as_ref()))
        {
            return Err(TransferError::RangeUnavailable);
        }
        self.copy_body(&mut response.body, stage, activity, true)
            .await
    }

    async fn copy_body(
        &self,
        body: &mut impl DownloadBody,
        stage: &Stage,
        activity: &SegmentActivity,
        ranged: bool,
    ) -> Result<(), TransferError> {
        let mut position = activity.request().start;
        while !activity.reached(position)
            && let Some((chunk, buffer)) = self.read(body).await.map_err(TransferError::Body)?
        {
            self.write_chunk(stage, &mut position, chunk, activity, Arc::new(buffer))
                .await?;
        }
        if ranged {
            activity.ended(position)
        } else {
            Ok(())
        }
    }

    async fn read(
        &self,
        body: &mut impl DownloadBody,
    ) -> Result<Option<(Bytes, Lease)>, FetchError> {
        let buffer = self.resources.buffers.acquire().await;
        let chunk = body.next_chunk().await?;
        Ok(chunk.map(|chunk| (chunk, buffer)))
    }

    async fn write_chunk(
        &self,
        stage: &Stage,
        position: &mut u64,
        chunk: Bytes,
        activity: &SegmentActivity,
        buffer: Arc<Lease>,
    ) -> Result<(), TransferError> {
        let length = chunk.len() as u64;
        self.resources
            .bytes_received
            .fetch_add(length, Ordering::Relaxed);
        if activity.exceeds_request(*position, length) {
            return Err(TransferError::RangeUnavailable);
        }
        let mut pieces = (0..chunk.len())
            .step_by(BUFFER_BYTES)
            .map(|start| chunk.slice(start..(start + BUFFER_BYTES).min(chunk.len())));
        while let Some((bytes, length)) = pieces.next().and_then(|bytes| {
            let length = activity.reserve(*position, bytes.len())?;
            Some((bytes, length))
        }) {
            self.resources.bandwidth.acquire(length).await;
            stage
                .write(
                    *position,
                    bytes.slice(..length),
                    buffer.clone(),
                    activity.written.clone(),
                )
                .await?;
            *position += length as u64;
        }
        Ok(())
    }
}

pub(crate) struct RangeValidator {
    resource: String,
    tag: Bytes,
    has_digest: bool,
}

impl RangeValidator {
    fn tag(&self) -> &[u8] {
        &self.tag
    }

    pub(crate) fn from_response(
        response: &DownloadResponse<impl DownloadBody>,
        has_digest: bool,
    ) -> Option<Self> {
        let representation = response.representation.as_ref()?;
        let DownloadEtag::Strong(tag) = representation.etag.as_ref()? else {
            return None;
        };
        Some(Self {
            resource: representation.resource.clone(),
            tag: tag.clone(),
            has_digest,
        })
    }

    fn matches(&self, actual: Option<&DownloadRepresentation>) -> bool {
        actual.is_some_and(|actual| {
            (self.has_digest || actual.resource == self.resource)
                && actual.etag.as_ref().is_none_or(
                    |etag| matches!(etag, DownloadEtag::Strong(tag) if *tag == self.tag),
                )
        })
    }
}
