// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Fixed LogShare routes, bounded uploads and deletion-token handling.
#![forbid(unsafe_code)]

use axlauncher_network_spi::auth::{AuthNetwork, Body, Request, Response, TransportError};
use serde::Deserialize;
use std::time::Duration;
use url::Url;

mod models;
pub use models::*;

const BASE: &str = "https://api.logshare.cn";
const USER_AGENT: &str = concat!("Axolotl-Launcher/", env!("CARGO_PKG_VERSION"));
const MAX_RETRY_AFTER: u32 = 30;
const MAX_REQUEST_BODY_BYTES: usize = 32 * 1024 * 1024;

pub struct LogShare<N> {
    network: N,
}
impl<N: AuthNetwork> LogShare<N> {
    pub fn new(network: N) -> Self {
        Self { network }
    }

    pub async fn limits(&self) -> Result<Limits, LogShareError> {
        self.json(&format!("{BASE}/v1/limits"), None, None, false)
            .await
    }

    pub async fn upload(&self, upload: &Upload) -> Result<Uploaded, LogShareError> {
        validate(upload)?;
        let body = encode_upload(upload, MAX_REQUEST_BODY_BYTES)?;
        let mut result: Uploaded = self
            .json(&format!("{BASE}/v1/log"), Some(body), None, false)
            .await?;
        validate_url(&result.url)?;
        if let Some(url) = &result.files_url {
            validate_url(url)?;
        }
        if result.deduplicated {
            result.token = None;
        }
        Ok(result)
    }

    pub async fn insights(&self, id: &LogId, file: &str) -> Result<Insights, LogShareError> {
        let mut url = Url::parse(&format!("{BASE}/v1/insights/{}", id.as_str()))
            .map_err(|_| LogShareError::InvalidResponse)?;
        if !file.is_empty() {
            let mut segments = url
                .path_segments_mut()
                .map_err(|_| LogShareError::InvalidResponse)?;
            segments.extend(file.split('/'));
        }
        self.json(url.as_str(), None, None, false).await
    }

    pub async fn delete(
        &self,
        token: &DeleteToken,
        ids: &[LogId],
    ) -> Result<Deleted, LogShareError> {
        if ids.is_empty() || ids.len() > 200 {
            return Err(LogShareError::InvalidRequest);
        }
        let ids = ids.iter().map(LogId::as_str).collect::<Vec<_>>();
        let ids = <[_]>::join(&ids, ",");
        self.json(&format!("{BASE}/v1/log/{ids}"), None, Some(token), true)
            .await
    }

    async fn json<T: for<'a> Deserialize<'a>>(
        &self,
        url: &str,
        body: Option<String>,
        token: Option<&DeleteToken>,
        delete: bool,
    ) -> Result<T, LogShareError> {
        let request = || request_for(url, body.as_deref(), token, delete);
        send_json(&self.network, request).await
    }
}

async fn send_json<'a, T: for<'de> Deserialize<'de>>(
    network: &impl AuthNetwork,
    request: impl Fn() -> Request<'a>,
) -> Result<T, LogShareError> {
    for attempt in 0..3 {
        let response = network.send(request()).await.map_err(transport)?;
        let Some(delay) = retry_delay(&response, attempt) else {
            return decode(response);
        };
        tokio::time::sleep(delay).await;
    }
    Err(LogShareError::Unavailable(503))
}

pub fn validate_body_size(upload: &Upload, limit: usize) -> Result<(), LogShareError> {
    validate(upload)?;
    encode_upload(upload, limit).map(drop)
}

fn encode_upload(upload: &Upload, limit: usize) -> Result<String, LogShareError> {
    let body = serde_json::to_string(upload).map_err(|_| LogShareError::InvalidRequest)?;
    if body.len() > limit.min(MAX_REQUEST_BODY_BYTES) {
        return Err(LogShareError::TooLarge);
    }
    Ok(body)
}

fn request_for<'a>(
    url: &'a str,
    body: Option<&str>,
    token: Option<&'a DeleteToken>,
    delete: bool,
) -> Request<'a> {
    let mut request = if delete {
        Request::delete(url, USER_AGENT)
    } else {
        Request::new(url, USER_AGENT)
    }
    .with_timeout(Duration::from_secs(30))
    .with_response_limit(8 * 1024 * 1024);
    if let Some(body) = body {
        request = request.with_body(Body::Json(body.to_owned())).with_gzip();
    }
    if let Some(token) = token {
        request = request.with_bearer(&token.0);
    }
    request
}
fn retry_delay(response: &Response, attempt: u8) -> Option<Duration> {
    if attempt >= 2 {
        return None;
    }
    let backoff = 1 << attempt;
    let seconds = match response.status {
        429 => response.retry_after_seconds.unwrap_or(backoff),
        503 => backoff,
        _ => return None,
    };
    (seconds <= MAX_RETRY_AFTER).then(|| Duration::from_secs(u64::from(seconds)))
}

fn validate(upload: &Upload) -> Result<(), LogShareError> {
    let bytes = upload
        .files
        .iter()
        .try_fold(0usize, |total, file| total.checked_add(file.content.len()))
        .ok_or(LogShareError::TooLarge)?;
    if upload.files.is_empty()
        || upload.files.len() > 200
        || bytes > 20 * 1024 * 1024
        || upload.source.len() > 64
    {
        return Err(LogShareError::TooLarge);
    }
    let mut names = std::collections::HashSet::new();
    if upload
        .files
        .iter()
        .any(|file| file.name.is_empty() || file.name.len() > 512 || !names.insert(&file.name))
    {
        return Err(LogShareError::InvalidRequest);
    }
    if upload.metadata.len() > 100
        || upload.metadata.iter().any(|entry| {
            entry.key.len() > 64 || entry.label.len() > 128 || entry.value.to_string().len() > 1024
        })
    {
        return Err(LogShareError::InvalidRequest);
    }
    Ok(())
}

fn validate_url(url: &Url) -> Result<(), LogShareError> {
    if url.scheme() != "https"
        || url.host_str() != Some("logshare.cn")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(LogShareError::InvalidResponse);
    }
    Ok(())
}

fn decode<T: for<'a> Deserialize<'a>>(response: Response) -> Result<T, LogShareError> {
    match response.status {
        200..=299 => {
            let value: serde_json::Value = serde_json::from_slice(&response.body)
                .map_err(|_| LogShareError::InvalidResponse)?;
            if value.get("success").and_then(serde_json::Value::as_bool) == Some(false) {
                return Err(LogShareError::InvalidResponse);
            }
            serde_json::from_value(value).map_err(|_| LogShareError::InvalidResponse)
        }
        413 => Err(LogShareError::TooLarge),
        429 => Err(LogShareError::RateLimited {
            retry_after: response.retry_after_seconds,
        }),
        500..=599 => Err(LogShareError::Unavailable(response.status)),
        status => {
            let value: serde_json::Value =
                serde_json::from_slice(&response.body).unwrap_or_default();
            Err(LogShareError::Rejected {
                code: status,
                message: value
                    .get("error")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("LogShare rejected the request")
                    .chars()
                    .take(500)
                    .collect(),
            })
        }
    }
}

fn transport(error: TransportError) -> LogShareError {
    match error {
        TransportError::InvalidResponse => LogShareError::InvalidResponse,
        TransportError::Unavailable | TransportError::Timeout => LogShareError::Transport,
    }
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/log_share/src/lib.rs"]
mod tests;
