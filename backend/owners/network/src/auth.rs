// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! HTTP transport for authentication requests.

use std::time::{Duration, Instant, SystemTime};

use axlauncher_network_spi::ServiceHost;
use axlauncher_network_spi::auth::{AuthNetwork, Body, Method, Request, Response, TransportError};
use axlauncher_observability::{Metrics, metric, redact_url};
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderValue, RETRY_AFTER, USER_AGENT};
use tracing::Instrument;
use url::Url;

mod callback;
pub use callback::{BrowserCallback, CallbackError};

const TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_BODY_BYTES: usize = 256 * 1024;
const MAX_KEYED_BODY_BYTES: usize = 8 * 1024 * 1024;

/// Sends authentication requests over HTTPS without redirecting credentials.
#[derive(Clone)]
pub struct AuthHttp {
    client: reqwest::Client,
    fallen_proxy: Option<ServiceHost>,
}

impl AuthHttp {
    pub fn desktop(dns: super::DnsResolution) -> Result<Self, TransportError> {
        let resolver = super::dns::DohResolver::new(super::DohConfig::for_resolution(dns))
            .map_err(|_| TransportError::Unavailable)?;
        reqwest::Client::builder()
            .dns_resolver(std::sync::Arc::new(resolver))
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TIMEOUT)
            .build()
            .map(|client| Self {
                client,
                fallen_proxy: None,
            })
            .map_err(|_| TransportError::Unavailable)
    }

    /// Enables forwarding for the launcher's Minecraft services requests.
    pub fn with_fallen_proxy(mut self, host: Option<ServiceHost>) -> Self {
        self.fallen_proxy = host;
        self
    }

    async fn send_to(&self, url: &str, request: Request<'_>) -> Result<Response, TransportError> {
        let api_key = request.api_key();
        let limit = request.response_limit().unwrap_or(if api_key.is_some() {
            MAX_KEYED_BODY_BYTES
        } else {
            MAX_BODY_BYTES
        });
        let gzip = request.is_gzip();
        let method = match request.method() {
            Method::Get => reqwest::Method::GET,
            Method::Post => reqwest::Method::POST,
            Method::Delete => reqwest::Method::DELETE,
        };
        let mut builder = self.client.request(method, url);
        if let Some(timeout) = request.timeout() {
            builder = builder.timeout(timeout);
        }
        let user_agent = request.user_agent;
        let bearer = request.bearer;
        if let Some(body) = request.into_body() {
            let (content_type, text) = match body {
                Body::Form(text) => ("application/x-www-form-urlencoded", text),
                Body::Json(text) => ("application/json", text),
            };
            builder = builder.header(CONTENT_TYPE, content_type);
            builder = attach_body(builder, gzip, text)?;
        }
        let builder = builder
            .header(ACCEPT, "application/json")
            .header(USER_AGENT, user_agent);
        let builder = match bearer {
            Some(token) => builder.bearer_auth(token),
            None => builder,
        };
        let builder = match api_key {
            Some(key) => builder.header("x-api-key", api_key_header(key.expose_secret())?),
            None => builder,
        };
        read_response(
            builder.send().await.map_err(request_error)?,
            api_key.is_some(),
            limit,
        )
        .await
    }
}

impl AuthNetwork for AuthHttp {
    async fn send(&self, request: Request<'_>) -> Result<Response, TransportError> {
        let started = Instant::now();
        let metrics = Metrics::global();
        metrics.counter(metric::NETWORK_REQUESTS).inc();
        let span = tracing::info_span!("network.auth", host = %redact_url(request.url));
        let result = self.send_inner(request).instrument(span).await;
        metrics
            .histogram(metric::NETWORK_DURATION)
            .observe(started.elapsed());
        if result.is_err() {
            metrics.counter(metric::NETWORK_FAILURES).inc();
        }
        result
    }
}

impl AuthHttp {
    async fn send_inner(&self, request: Request<'_>) -> Result<Response, TransportError> {
        if let Some(host) = &self.fallen_proxy
            && let Some(url) = fallen_service_url(&request, host)
        {
            return self.send_to(url.as_str(), request).await;
        }
        self.send_to(request.url, request).await
    }
}

fn attach_body(
    builder: reqwest::RequestBuilder,
    gzip: bool,
    text: String,
) -> Result<reqwest::RequestBuilder, TransportError> {
    if gzip {
        return Ok(builder
            .header("Content-Encoding", "gzip")
            .body(gzip_body(text.as_bytes())?));
    }
    Ok(builder.body(text))
}

fn gzip_body(body: &[u8]) -> Result<Vec<u8>, TransportError> {
    use std::io::Write;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(body)
        .map_err(|_| TransportError::InvalidResponse)?;
    encoder
        .finish()
        .map_err(|_| TransportError::InvalidResponse)
}

fn api_key_header(key: &str) -> Result<HeaderValue, TransportError> {
    let mut value = HeaderValue::from_str(key).map_err(|_| TransportError::InvalidResponse)?;
    value.set_sensitive(true);
    Ok(value)
}

fn fallen_service_url(request: &Request<'_>, host: &ServiceHost) -> Option<Url> {
    if !request.is_minecraft_service() {
        return None;
    }
    let mut url = Url::parse(request.url).ok()?;
    let supported = match url.path() {
        "/launcher/login" => request.is_json_post(),
        "/entitlements/license" | "/minecraft/profile" => request.method() == Method::Get,
        _ => false,
    };
    if !supported
        || url.scheme() != "https"
        || url.host_str() != Some("api.minecraftservices.com")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.set_host(Some(&format!("services.{}", host.as_str())))
        .ok()?;
    Some(url)
}

fn request_error(error: reqwest::Error) -> TransportError {
    if error.is_timeout() {
        TransportError::Timeout
    } else {
        TransportError::Unavailable
    }
}

async fn read_response(
    mut response: reqwest::Response,
    keyed: bool,
    limit: usize,
) -> Result<Response, TransportError> {
    let status = response.status();
    let mut reply = Response::new(status.as_u16(), Vec::new());
    if !status.is_success() {
        reply.retry_after_seconds = retry_after_seconds(response.headers());
    }
    if keyed && !status.is_success() {
        return Ok(reply);
    }
    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        return Err(TransportError::InvalidResponse);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(request_error)? {
        if chunk.len() > limit - body.len() {
            return Err(TransportError::InvalidResponse);
        }
        body.extend_from_slice(&chunk);
    }
    reply.body = body;
    Ok(reply)
}

fn retry_after_seconds(headers: &reqwest::header::HeaderMap) -> Option<u32> {
    let value = headers.get(RETRY_AFTER)?.to_str().ok()?;
    let delay = super::transfer::retry_delay(value, SystemTime::now())?;
    let seconds = delay.as_secs() + u64::from(delay.subsec_nanos() != 0);
    Some(u32::try_from(seconds).unwrap_or(u32::MAX))
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/network/src/auth.rs"]
mod tests;
