// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! One candidate source and its resumable transfer attempt.

use std::borrow::Cow;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::Duration;

use axlauncher_network_spi::{DownloadProtocol, FetchError, Network};
use axlauncher_storage::AtomicFile;
use url::{Origin, Url};

use super::DownloadPolicy;
use crate::resources::Quotas;
use crate::weighted::{FileShare, WeightedConnections};
use axlauncher_download_spi::{DownloadFailure, DownloadMode};

pub(super) struct SourceResources<'a> {
    policy: &'a DownloadPolicy,
    resources: &'a TransferResources,
    hosts: &'a Quotas<String>,
    connection_shares: &'a [WeightedConnections; 2],
}

impl<'a> SourceResources<'a> {
    pub(super) fn new(
        policy: &'a DownloadPolicy,
        resources: &'a TransferResources,
        hosts: &'a Quotas<String>,
        connection_shares: &'a [WeightedConnections; 2],
    ) -> Self {
        Self {
            policy,
            resources,
            hosts,
            connection_shares,
        }
    }
}
use crate::DownloadJob;
use crate::connections::Lane;
use crate::ranges::{FileTransfer, TransferMode};
use crate::retry::{Attempts, Delay, WaitBudget, cooldown_jitter};
use crate::stage::Stage;
use crate::transfer::{SmallAsset, Transfer, TransferError, TransferResources};
use crate::verify::{Verification, has_digest, verify};

#[derive(Clone, Copy)]
pub(super) struct SourcePriority {
    pub(super) delay: Duration,
    pub(super) used: bool,
    status: Option<u16>,
}

pub(super) struct Source<'a> {
    url: Cow<'a, str>,
    origin: Option<Origin>,
    host: Option<String>,
    attempts: Attempts,
    delay: Option<Delay>,
    cooldown_jitter: Duration,
    error: Option<TransferError>,
    mode: TransferMode,
    staging: Option<AtomicFile>,
    written: u64,
    integrity_retry_used: bool,
    exhausted: bool,
    done: bool,
}

impl<'a> Source<'a> {
    pub(super) fn new(url: Cow<'a, str>, job: DownloadJob<'_>) -> Self {
        let parsed = Url::parse(&url)
            .ok()
            .filter(|url| matches!(url.scheme(), "http" | "https"));
        // Mirror rate limits count every request for an object, so assets
        // from a mirror keep one whole-object request.
        let whole =
            job.mode == DownloadMode::MinecraftAsset && !job.sources.contains(&url.as_ref());
        Self {
            url,
            origin: parsed.as_ref().map(Url::origin),
            host: parsed.as_ref().and_then(Url::host_str).map(str::to_owned),
            attempts: Attempts::default(),
            delay: None,
            cooldown_jitter: cooldown_jitter(),
            error: None,
            mode: if whole {
                TransferMode::Whole
            } else {
                TransferMode::default()
            },
            staging: None,
            written: 0,
            integrity_retry_used: false,
            exhausted: false,
            done: false,
        }
    }

    pub(super) async fn attempt(
        &mut self,
        engine: &SourceResources<'_>,
        network: &impl Network,
        job: DownloadJob<'_>,
        check: Option<&Verification>,
        wait: &mut WaitBudget,
        written: &Arc<AtomicU64>,
    ) -> Result<AtomicFile, TransferError> {
        let result = self
            .receive(engine, network, job, check, wait, written)
            .await;
        if result.is_err() {
            self.settle_progress(written);
        }
        result
    }

    async fn receive(
        &mut self,
        engine: &SourceResources<'_>,
        network: &impl Network,
        job: DownloadJob<'_>,
        check: Option<&Verification>,
        wait: &mut WaitBudget,
        written: &Arc<AtomicU64>,
    ) -> Result<AtomicFile, TransferError> {
        let (Some(host), Some(origin)) = (self.host.as_ref(), self.origin.as_ref()) else {
            return Err(TransferError::Open(FetchError::Fatal(
                "invalid download URL".into(),
            )));
        };
        let limit = engine
            .policy
            .connections_per_host
            .min(network.download_connection_limit(host));
        let host = engine.hosts.for_key(host.clone(), limit);
        let asset = job.mode == DownloadMode::MinecraftAsset;
        let lane = Lane::for_mode(job.mode);
        let protocol = if asset {
            DownloadProtocol::Automatic
        } else {
            engine.policy.protocol
        };
        let buffered = check.is_none().then(|| SmallAsset::for_job(job)).flatten();
        let share = self.file_share(engine, job, protocol, buffered.is_some());
        let transfer = Transfer {
            resources: engine.resources,
            protocol,
            network,
            source: &self.url,
            origin,
            attempts: &self.attempts,
            host: &host,
            share: share.as_ref(),
            asset,
            lane,
        };
        written.store(self.written, Ordering::Relaxed);
        if let Some(asset) = buffered {
            return transfer.buffered_asset(asset, written).await;
        }
        let strategy = FileTransfer {
            transfer: &transfer,
            parallelism: engine.policy.connections_per_file.get(),
            min_split: engine.policy.min_split.get(),
            has_digest: has_digest(job, check),
            probe_unknown: job.mode == DownloadMode::Standalone,
            written,
        };
        let mut staging =
            receive_to_disk(strategy, job, &mut self.staging, &mut self.mode, wait).await?;
        self.verify_stage(&mut staging, job, check).await?;
        Ok(staging)
    }

    /// Registers a file that splits its ranges by the connections other files leave free.
    ///
    /// Ranged assets join HTTP/1.1 files, so the last large objects of a batch
    /// spread across connections. A buffered asset makes one request and may
    /// hedge it, which a single-connection share would block.
    fn file_share<'r>(
        &self,
        engine: &SourceResources<'r>,
        job: DownloadJob<'_>,
        protocol: DownloadProtocol,
        buffered: bool,
    ) -> Option<FileShare<'r>> {
        let ranged_asset =
            job.mode == DownloadMode::MinecraftAsset && !matches!(self.mode, TransferMode::Whole);
        (!buffered && (protocol == DownloadProtocol::Http1 || ranged_asset)).then(|| {
            engine.connection_shares[Lane::for_mode(job.mode) as usize]
                .register(job.size, engine.policy.connections_per_file.get())
        })
    }

    fn settle_progress(&mut self, written: &AtomicU64) {
        if matches!(self.mode, TransferMode::Paused(_)) {
            self.written = written.load(Ordering::Relaxed);
        } else {
            self.written = 0;
            written.store(0, Ordering::Relaxed);
        }
    }

    async fn verify_stage(
        &mut self,
        staging: &mut AtomicFile,
        job: DownloadJob<'_>,
        check: Option<&Verification>,
    ) -> Result<(), TransferError> {
        let result = verify(staging, job, check).await;
        if matches!(result, Err(TransferError::IntegrityMismatch(_))) {
            self.mode = TransferMode::Whole;
        }
        result
    }

    pub(super) async fn ready(
        &mut self,
        SourcePriority { delay, status, .. }: SourcePriority,
        wait: &mut WaitBudget,
    ) -> bool {
        if delay.is_zero() {
            return true;
        }
        if wait.allows(delay) {
            wait.wait(delay).await;
        } else {
            self.done = true;
            self.exhausted = true;
            let error = status.map_or(TransferError::RetryWaitExceeded, TransferError::CoolingDown);
            self.error.get_or_insert(error);
        }
        false
    }

    pub(super) fn priority(&self, resources: &TransferResources) -> Option<SourcePriority> {
        if self.done {
            return None;
        }
        let server = self
            .origin
            .as_ref()
            .and_then(|origin| resources.cooldown(origin, self.cooldown_jitter));
        let local = self.delay.map_or(Duration::ZERO, Delay::remaining);
        let delay = server.map_or(local, |(_, remaining)| local.max(remaining));
        Some(SourcePriority {
            delay,
            used: self.attempts.request_count() != 0,
            status: server.map(|(status, _)| status),
        })
    }

    pub(super) fn failed(&mut self, error: TransferError) {
        let cooling = matches!(error, TransferError::CoolingDown(_));
        let retry_integrity = matches!(error, TransferError::IntegrityMismatch(_))
            && !std::mem::replace(&mut self.integrity_retry_used, true);
        if error.retryable() || retry_integrity || cooling {
            self.exhausted = !self.attempts.can_recover();
            self.delay = (!self.exhausted && !error.origin_throttle())
                .then(|| self.attempts.backoff(error.retry_hint()));
        } else {
            self.done = true;
            self.exhausted = matches!(
                error,
                TransferError::RangeWaitExceeded(_)
                    | TransferError::RecoveryExhausted
                    | TransferError::RangeRecoveryExhausted(_)
            );
        }
        self.done |= self.exhausted;
        if !cooling || self.error.is_none() {
            self.error = Some(error);
        }
    }

    pub(super) fn failure_rank(&self) -> Option<u8> {
        Some(match self.error.as_ref()? {
            TransferError::IntegrityMismatch(_) | TransferError::Invalid(_) => 4,
            TransferError::RecoveryExhausted
            | TransferError::RangeRecoveryExhausted(_)
            | TransferError::RangeWaitExceeded(_)
            | TransferError::Body(_) => 3,
            TransferError::Open(FetchError::HttpRetryable { .. }) => 2,
            TransferError::CoolingDown(_) | TransferError::RetryWaitExceeded => 0,
            _ => 1,
        })
    }

    pub(super) fn not_found(&self) -> bool {
        matches!(
            self.error,
            Some(TransferError::Open(FetchError::Rejected {
                status: 404,
                ..
            }))
        )
    }

    fn is_original(&self, originals: &[&str]) -> bool {
        originals.contains(&self.url.as_ref())
    }

    fn permits_missing(&self, originals: &[&str]) -> bool {
        self.not_found()
            || (!self.is_original(originals)
                && !self.integrity_retry_used
                && mirror_unavailable(self.error.as_ref()))
    }

    pub(super) fn describe_failure(&self) -> String {
        let error = self.error.as_ref().expect("attempted source");
        let origin = self
            .origin
            .as_ref()
            .map_or_else(|| "invalid source".into(), Origin::ascii_serialization);
        let requests = self.attempts.request_count();
        let exhausted = if self.exhausted
            && !matches!(
                error,
                TransferError::RecoveryExhausted | TransferError::RangeRecoveryExhausted(_)
            ) {
            ", retry budget exhausted"
        } else {
            ""
        };
        format!("{error} ({origin}, {requests} requests{exhausted})")
    }
}

async fn receive_to_disk(
    transfer: FileTransfer<'_, '_, impl Network>,
    job: DownloadJob<'_>,
    paused: &mut Option<AtomicFile>,
    mode: &mut TransferMode,
    wait: &mut WaitBudget,
) -> Result<AtomicFile, TransferError> {
    let mut staging = match paused.take() {
        Some(staging) => staging,
        None => Stage::create(job.destination).await?,
    };
    if let Err(error) = transfer
        .run(job.destination, job.size, &mut staging, mode, wait)
        .await
    {
        if matches!(mode, TransferMode::Paused(_)) {
            *paused = Some(staging);
        }
        return Err(error);
    }
    Ok(staging)
}

pub(super) fn source_failure(sources: &[Source<'_>], originals: &[&str]) -> DownloadFailure {
    // A caller can explicitly list the same URL that the mirror policy supplies.
    let missing = sources
        .iter()
        .find(|source| source.is_original(originals) && source.not_found());
    if let Some(missing) = missing
        && sources
            .iter()
            .all(|source| source.permits_missing(originals))
    {
        return DownloadFailure::NotFound(missing.describe_failure());
    }
    let Some(source) = sources
        .iter()
        .filter_map(|source| Some((source.failure_rank()?, source)))
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, source)| source)
    else {
        return "no download source supplied".into();
    };
    DownloadFailure::Other(source.describe_failure())
}

fn mirror_unavailable(error: Option<&TransferError>) -> bool {
    match error {
        Some(
            TransferError::RangeRecoveryExhausted(error) | TransferError::RangeWaitExceeded(error),
        ) => mirror_unavailable(Some(error)),
        Some(TransferError::CoolingDown(_) | TransferError::RetryWaitExceeded) => true,
        Some(error) => error.retryable(),
        None => false,
    }
}
