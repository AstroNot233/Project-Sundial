//! Bounded transport for credential-free metadata requests.

use std::time::{Duration, Instant, SystemTime};

use axlauncher_observability::{Metrics, metric, redact_url};
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, LOCATION, RETRY_AFTER};
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode};
use tokio::time::{Instant as DeadlineClock, sleep};
use tracing::Instrument;
use url::Url;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(12);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const RETRY_DELAY: Duration = Duration::from_millis(200);
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;
const DEFAULT_COOLDOWN_SECONDS: u32 = 60;

/// A metadata client that does not redirect, use mirrors, or send credentials.
pub struct MetadataHttp {
    client: Client,
    request_timeout: Option<Duration>,
}

pub enum MetadataMethod {
    Get,
    Head,
    PostJson(Vec<u8>),
}

pub enum MetadataResponse {
    Body(Vec<u8>),
    Redirect { status: u16, location: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataError {
    Http(u16),
    Timeout,
    Transport,
    BodyTooLarge,
}

impl MetadataHttp {
    pub fn desktop(user_agent: &str) -> Result<Self, MetadataError> {
        Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .user_agent(user_agent)
            .build()
            .map(|client| Self {
                client,
                request_timeout: Some(REQUEST_TIMEOUT),
            })
            .map_err(|_| MetadataError::Transport)
    }

    /// Supplies a preconfigured HTTP client, for example for loopback tests.
    pub fn new(client: Client) -> Self {
        Self {
            client,
            request_timeout: None,
        }
    }

    /// An exhausted rate window can accompany an unsuccessful or incomplete response.
    pub async fn send(
        &self,
        method: MetadataMethod,
        url: Url,
        accept: &'static str,
    ) -> Result<(Option<u32>, Result<MetadataResponse, MetadataError>), MetadataError> {
        let started = Instant::now();
        let metrics = Metrics::global();
        metrics.counter(metric::NETWORK_REQUESTS).inc();
        let span = tracing::info_span!("network.metadata", host = %redact_url(url.as_str()));
        let result = self.send_inner(method, url, accept).instrument(span).await;
        metrics
            .histogram(metric::NETWORK_DURATION)
            .observe(started.elapsed());
        let failed = match &result {
            Err(_) => true,
            Ok((_, response)) => response.is_err(),
        };
        if failed {
            metrics.counter(metric::NETWORK_FAILURES).inc();
        }
        result
    }

    async fn send_inner(
        &self,
        method: MetadataMethod,
        url: Url,
        accept: &'static str,
    ) -> Result<(Option<u32>, Result<MetadataResponse, MetadataError>), MetadataError> {
        let request = match method {
            MetadataMethod::Get => self.client.get(url),
            MetadataMethod::Head => self.client.head(url),
            MetadataMethod::PostJson(body) => self
                .client
                .post(url)
                .header(CONTENT_TYPE, "application/json")
                .body(body),
        };
        let response = send_api_request(request.header(ACCEPT, accept), self.request_timeout)
            .await
            .map_err(request_error)?;
        let status = response.status();
        let cooldown = cooldown_seconds(status, response.headers());
        Ok((cooldown, metadata(response).await))
    }
}

/// API reads can reconnect once when their effective request budget is known.
pub(super) async fn send_api_request(
    request: RequestBuilder,
    default_timeout: Option<Duration>,
) -> reqwest::Result<Response> {
    let (client, request) = request.build_split();
    let request = request?;
    let Some(budget) = request.timeout().copied().or(default_timeout) else {
        return client.execute(request).await;
    };
    let retry = match *request.method() {
        Method::GET | Method::HEAD => request.try_clone(),
        _ => return client.execute(request).await,
    };
    let started = DeadlineClock::now();
    let result = client.execute(request).await;
    let (Some(mut retry), Err(error)) = (retry, &result) else {
        return result;
    };
    if !retryable_read_error(error) || budget.saturating_sub(started.elapsed()) <= RETRY_DELAY {
        return result;
    }
    sleep(RETRY_DELAY).await;
    let remaining = budget.saturating_sub(started.elapsed());
    if remaining.is_zero() {
        return result;
    }
    *retry.timeout_mut() = Some(remaining);
    client.execute(retry).await
}

fn retryable_read_error(error: &reqwest::Error) -> bool {
    // A connection deadline can expire before the overall request deadline.
    error.is_connect() || (error.is_request() && !error.is_timeout())
}

async fn metadata(response: Response) -> Result<MetadataResponse, MetadataError> {
    let status = response.status();
    if status.is_success() {
        return read_body(response).await.map(MetadataResponse::Body);
    }
    if status.is_redirection()
        && let Some(location) = response.headers().get(LOCATION)
        && let Ok(location) = location.to_str()
    {
        return Ok(MetadataResponse::Redirect {
            status: status.as_u16(),
            location: location.to_owned(),
        });
    }
    Err(MetadataError::Http(status.as_u16()))
}
fn request_error(error: reqwest::Error) -> MetadataError {
    if error.is_timeout() {
        MetadataError::Timeout
    } else {
        MetadataError::Transport
    }
}

fn cooldown_seconds(status: StatusCode, headers: &HeaderMap) -> Option<u32> {
    let number = |name: &str| headers.get(name)?.to_str().ok()?.parse::<u32>().ok();
    if status != StatusCode::TOO_MANY_REQUESTS && number("x-ratelimit-remaining") != Some(0) {
        return None;
    }
    let retry_after = headers
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| super::transfer::retry_delay(value, SystemTime::now()))
        .map(|delay| {
            let seconds = delay
                .as_secs()
                .saturating_add(u64::from(delay.subsec_nanos() != 0));
            u32::try_from(seconds).unwrap_or(u32::MAX)
        });
    Some(
        retry_after
            .into_iter()
            .chain(number("x-ratelimit-reset"))
            .max()
            .unwrap_or(DEFAULT_COOLDOWN_SECONDS)
            .max(1),
    )
}

async fn read_body(mut response: Response) -> Result<Vec<u8>, MetadataError> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES as u64)
    {
        return Err(MetadataError::BodyTooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(request_error)? {
        if chunk.len() > MAX_BODY_BYTES - body.len() {
            return Err(MetadataError::BodyTooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/network/src/metadata.rs"]
mod tests;
