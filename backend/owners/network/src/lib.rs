// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! HTTP and protocol clients.

use std::io::{self, Read};
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axlauncher_network_spi::{
    DownloadBody, DownloadMirror, DownloadProtocol, DownloadResponse, FetchError, FetchKind,
    Network, RangeRequest,
};
use axlauncher_observability::{Metrics, metric, redact_url};
use tracing::Instrument;
use url::Url;

pub mod auth;
mod dns;
mod file_pool;
pub mod metadata;
mod mirrors;
pub mod project_images;
mod transfer;

pub use dns::{DnsResolution, DohConfig, DohUpstream};
pub use mirrors::{MirrorHosts, MirrorPreference, MirrorSettings};

const METADATA_TIMEOUT: Duration = Duration::from_secs(120);

/// A network provider that has not been given a transport yet.
///
/// Replacing this with a real HTTP client is the only change a caller sees.
#[derive(Debug, Default)]
pub struct UnimplementedNetwork;

impl Network for UnimplementedNetwork {
    async fn fetch(&self, _url: &str) -> Result<Vec<u8>, FetchError> {
        Err(FetchError::Fatal("no transport configured".into()))
    }
}

/// An HTTP provider backed by a `reqwest::Client` supplied by the caller.
#[derive(Debug, Clone)]
pub struct ReqwestNetwork {
    client: reqwest::Client,
    file_auto: file_pool::FilePool,
    file_http1: reqwest::Client,
    file_http2: file_pool::FilePool,
    mirrors: Option<Arc<mirrors::Mirrors>>,
    request_policy: Option<fn(&Url) -> bool>,
    range_redirect: Option<transfer::RangeRedirect>,
}

impl ReqwestNetwork {
    /// A provider that sends every request through `client`.
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            file_auto: file_pool::FilePool::single(client.clone()),
            file_http1: client.clone(),
            file_http2: file_pool::FilePool::single(client.clone()),
            client,
            mirrors: None,
            request_policy: None,
            range_redirect: None,
        }
    }

    /// The desktop client with bounded connection and request times.
    pub fn desktop() -> Result<Self, FetchError> {
        Self::with_doh(DohConfig::default())
    }

    /// The desktop client with the current download source preferences.
    pub fn desktop_with_mirrors(
        settings: MirrorSettings,
        dns: DnsResolution,
    ) -> Result<Self, FetchError> {
        Self::build(DohConfig::for_resolution(dns), settings, None, None)
    }

    /// Builds separate pools for metadata and file transfers with one DNS policy.
    pub fn with_doh(config: DohConfig) -> Result<Self, FetchError> {
        Self::build(config, MirrorSettings::default(), None, None)
    }

    /// A desktop client scoped to the caller's allowed origins, including redirects.
    pub fn desktop_with_download_policy(
        dns: DnsResolution,
        allow: fn(&Url) -> bool,
        range_redirect_host: Option<&'static str>,
    ) -> Result<Self, FetchError> {
        Self::build(
            DohConfig::for_resolution(dns),
            MirrorSettings::default(),
            Some(allow),
            range_redirect_host,
        )
    }

    fn build(
        config: DohConfig,
        settings: MirrorSettings,
        allow: Option<fn(&Url) -> bool>,
        range_redirect_host: Option<&'static str>,
    ) -> Result<Self, FetchError> {
        let resolver = Arc::new(dns::DohResolver::new(config)?);
        let user_agent = format!(
            "Axolotl-Launcher/{} ({})",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS
        );
        let builder = || {
            reqwest::Client::builder()
                .dns_resolver(resolver.clone())
                .user_agent(&user_agent)
                .redirect(redirect_policy(allow))
                .pool_idle_timeout(Duration::from_secs(15 * 60))
                .connect_timeout(Duration::from_secs(15))
        };
        let build = |builder: reqwest::ClientBuilder| {
            builder
                .build()
                .map_err(|error| FetchError::Fatal(error.to_string()))
        };
        let range_redirect = range_redirect_host
            .zip(allow)
            .map(|(host, allow)| {
                build(builder().redirect(reqwest::redirect::Policy::none()))
                    .map(|client| transfer::RangeRedirect::new(host, client, allow))
            })
            .transpose()?;
        Ok(Self {
            client: build(builder().timeout(METADATA_TIMEOUT))?,
            file_auto: file_pool::FilePool::build(builder)?,
            file_http1: build(builder().http1_only())?,
            file_http2: file_pool::FilePool::build(|| builder().http2_prior_knowledge())?,
            mirrors: Some(Arc::new(mirrors::Mirrors::new(settings))),
            request_policy: allow,
            range_redirect,
        })
    }

    fn check_target(&self, url: &str) -> Result<(), FetchError> {
        if self
            .request_policy
            .is_some_and(|allow| !Url::parse(url).is_ok_and(|url| allow(&url)))
        {
            return Err(FetchError::Fatal(
                "request target is outside the download policy".into(),
            ));
        }
        Ok(())
    }

    fn alternate(&self, url: &str, kind: FetchKind) -> Option<DownloadMirror> {
        self.mirrors.as_ref()?.alternate(url, kind)
    }

    fn connect_failed(&self, url: &str) {
        if let Some(mirrors) = &self.mirrors {
            mirrors.connect_failed(url);
        }
    }

    fn fetch_request_error(&self, url: &str, error: reqwest::Error) -> FetchError {
        if error.is_connect() {
            self.connect_failed(url);
        }
        FetchError::Retryable(error.to_string())
    }

    async fn fetch_exact(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        let started = Instant::now();
        let metrics = Metrics::global();
        metrics.counter(metric::NETWORK_REQUESTS).inc();
        let span = tracing::info_span!("network.fetch", host = %redact_url(url));
        let result = self.fetch_exact_inner(url).instrument(span).await;
        metrics
            .histogram(metric::NETWORK_DURATION)
            .observe(started.elapsed());
        if result.is_err() {
            metrics.counter(metric::NETWORK_FAILURES).inc();
        }
        result
    }

    async fn fetch_exact_inner(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        self.check_target(url)?;
        let _permit = match self.mirrors.as_ref().and_then(|mirrors| {
            let parsed = Url::parse(url).ok()?;
            mirrors.buffered_quota(parsed.host_str()?)
        }) {
            Some(quota) => Some(quota.acquire().await.expect("mirror quota is never closed")),
            None => None,
        };
        let response = metadata::send_api_request(self.client.get(url), METADATA_TIMEOUT)
            .await
            .map_err(|error| self.fetch_request_error(url, error))?;
        let status = response.status();
        let bytes = response
            .bytes()
            .await
            .map_err(|error| FetchError::Retryable(error.to_string()))?
            .to_vec();

        if status.is_success() {
            return Ok(bytes);
        }
        Err(status_error(status, bytes))
    }
}

fn redirect_policy(allow: Option<fn(&Url) -> bool>) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if allow.is_some_and(|allow| !allow(attempt.url())) {
            return attempt.error("redirect target is outside the download policy");
        }
        redirect(attempt)
    })
}

fn redirect(attempt: reqwest::redirect::Attempt<'_>) -> reqwest::redirect::Action {
    if attempt.url().scheme() != "https"
        && attempt.previous().iter().any(|url| url.scheme() == "https")
    {
        return attempt.error("refusing to downgrade an HTTPS request");
    }
    reqwest::redirect::Policy::default().redirect(attempt)
}

impl Network for ReqwestNetwork {
    async fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        self.fetch_with(url, FetchKind::Metadata, std::convert::identity)
            .await
    }

    async fn fetch_with<T, E>(
        &self,
        url: &str,
        kind: FetchKind,
        accept: impl Fn(Result<Vec<u8>, FetchError>) -> Result<T, E>,
    ) -> Result<T, E> {
        fetch_alternate(url, self.alternate(url, kind), async |source| {
            accept(self.fetch_exact(source).await)
        })
        .await
    }

    fn download_mirror(&self, url: &str, has_digest: bool) -> Option<DownloadMirror> {
        let kind = if has_digest {
            FetchKind::File
        } else {
            FetchKind::UnverifiedFile
        };
        self.alternate(url, kind)
    }

    fn download_connection_limit(&self, host: &str) -> NonZeroUsize {
        self.mirrors.as_ref().map_or(NonZeroUsize::MAX, |mirrors| {
            mirrors.download_connection_limit(host)
        })
    }

    async fn open_download(
        &self,
        url: &str,
        protocol: DownloadProtocol,
        range: Option<RangeRequest<'_>>,
    ) -> Result<DownloadResponse<impl DownloadBody>, FetchError> {
        let started = Instant::now();
        let metrics = Metrics::global();
        metrics.counter(metric::NETWORK_REQUESTS).inc();
        let span = tracing::info_span!(
            "network.download",
            host = %redact_url(url),
            protocol = ?protocol
        );
        let result = open_download_inner(self, url, protocol, range)
            .instrument(span)
            .await;
        metrics
            .histogram(metric::NETWORK_DURATION)
            .observe(started.elapsed());
        if result.is_err() {
            metrics.counter(metric::NETWORK_FAILURES).inc();
        }
        result
    }
}

async fn open_download_inner(
    network: &ReqwestNetwork,
    url: &str,
    protocol: DownloadProtocol,
    range: Option<RangeRequest<'_>>,
) -> Result<DownloadResponse<impl DownloadBody>, FetchError> {
    network.check_target(url)?;
    let open = async |client: &reqwest::Client, version| {
        transfer::open(
            client,
            url,
            version,
            range,
            network.range_redirect.as_ref(),
            || network.connect_failed(url),
        )
        .await
    };
    let response = match protocol {
        DownloadProtocol::Automatic => {
            network
                .file_auto
                .send(url, async |client| open(client, None).await)
                .await
        }
        DownloadProtocol::Http1 => open(&network.file_http1, Some(reqwest::Version::HTTP_11)).await,
        DownloadProtocol::Http2 => {
            let version = Some(reqwest::Version::HTTP_2);
            network
                .file_http2
                .send(url, async |client| open(client, version).await)
                .await
        }
    };
    response.map_err(FetchError::from)
}

async fn fetch_alternate<T, E>(
    original: &str,
    mirror: Option<DownloadMirror>,
    fetch: impl AsyncFn(&str) -> Result<T, E>,
) -> Result<T, E> {
    let Some(mirror) = mirror else {
        return fetch(original).await;
    };
    if mirror.preferred {
        return match fetch(&mirror.url).await {
            Ok(value) => Ok(value),
            Err(_) => fetch(original).await,
        };
    }
    let original = fetch(original).await;
    match original {
        Ok(_) => original,
        Err(_) => fetch(&mirror.url).await.or(original),
    }
}

/// The error a non-success response stands for.
///
/// The body travels with a client error because an API can answer "this
/// version does not exist" as a 4xx whose body says so. A server error is
/// retryable and its body is a page, not an answer, so it is not kept.
fn status_error(status: reqwest::StatusCode, body: Vec<u8>) -> FetchError {
    if status.is_client_error() {
        return FetchError::Rejected {
            status: status.as_u16(),
            body,
        };
    }
    FetchError::Retryable(format!("HTTP {status}"))
}

/// Whether `bytes` hashes to `expected_sha1`, compared without regard to hex case.
pub fn verify(bytes: &[u8], expected_sha1: &str) -> bool {
    matches_sha1(sha1_smol::Sha1::from(bytes), expected_sha1)
}

/// Verifies a stream of bytes without retaining it in memory.
pub fn verify_reader(source: impl Read, expected_sha1: &str) -> io::Result<bool> {
    verify_reader_any(source, Some(expected_sha1), &[])
}

/// A stream matches if its digest equals any digest approved by the manifest.
pub fn verify_reader_any(
    mut source: impl Read,
    primary: Option<&str>,
    alternatives: &[String],
) -> io::Result<bool> {
    let mut hash = sha1_smol::Sha1::new();
    let mut buffer = [0; 8192];
    loop {
        match source.read(&mut buffer) {
            Ok(0) => {
                let actual = hex::encode(hash.digest().bytes());
                return Ok(primary
                    .into_iter()
                    .chain(alternatives.iter().map(String::as_str))
                    .any(|expected| actual.eq_ignore_ascii_case(expected)));
            }
            Ok(count) => hash.update(&buffer[..count]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
}

fn matches_sha1(hash: sha1_smol::Sha1, expected: &str) -> bool {
    hex::encode(hash.digest().bytes()).eq_ignore_ascii_case(expected)
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/network/src/lib.rs"]
mod tests;
