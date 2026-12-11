// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use serde::{Deserialize, Deserializer, Serialize};
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct LogId(String);
impl LogId {
    pub fn new(value: &str) -> Option<Self> {
        (!value.is_empty()
            && value.len() <= 128
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte)))
        .then(|| Self(value.to_owned()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl<'a> Deserialize<'a> for LogId {
    fn deserialize<D: Deserializer<'a>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::new(&value).ok_or_else(|| serde::de::Error::custom("invalid LogShare ID"))
    }
}

#[derive(Clone, Deserialize)]
pub struct DeleteToken(pub(super) String);
impl std::fmt::Debug for DeleteToken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("DeleteToken([redacted])")
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub max_files: usize,
    pub max_total_bytes: usize,
    pub max_request_body_bytes: usize,
}
#[derive(Serialize)]
pub struct Upload {
    pub files: Vec<UploadFile>,
    pub metadata: Vec<MetadataEntry>,
    pub source: String,
}
#[derive(Serialize)]
pub struct UploadFile {
    pub name: String,
    pub content: String,
}
#[derive(Serialize)]
pub struct MetadataEntry {
    pub key: String,
    pub value: serde_json::Value,
    pub label: String,
    pub visible: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Uploaded {
    pub id: LogId,
    pub url: Url,
    pub files_url: Option<Url>,
    pub token: Option<DeleteToken>,
    #[serde(default)]
    pub deduplicated: bool,
    #[serde(default)]
    pub requires_file_selection: bool,
    #[serde(default)]
    pub files: Vec<UploadedFile>,
}
#[derive(Debug, Clone, Deserialize)]
pub struct UploadedFile {
    pub name: String,
    pub size: Option<usize>,
    pub lines: Option<usize>,
}
#[derive(Debug, Clone, Deserialize)]
pub struct Deleted {
    pub deleted: Vec<LogId>,
    #[serde(default)]
    pub failed: Vec<DeleteFailure>,
}
#[derive(Debug, Clone, Deserialize)]
pub struct DeleteFailure {
    pub id: LogId,
    pub message: String,
    pub code: u16,
}
pub type Insights = serde_json::Value;

#[derive(Debug, Clone)]
pub enum LogShareError {
    Transport,
    RateLimited { retry_after: Option<u32> },
    Unavailable(u16),
    Rejected { code: u16, message: String },
    InvalidResponse,
    TooLarge,
    InvalidRequest,
}
impl std::fmt::Display for LogShareError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transport => formatter.write_str("Could not connect to LogShare."),
            Self::RateLimited { retry_after } => write!(
                formatter,
                "LogShare rate limit reached. Retry after {retry_after:?} seconds."
            ),
            Self::Unavailable(code) => write!(formatter, "LogShare is unavailable ({code})."),
            Self::Rejected { code, message } => write!(
                formatter,
                "LogShare rejected the request ({code}): {message}"
            ),
            Self::InvalidResponse => formatter.write_str("LogShare returned an invalid response."),
            Self::TooLarge => formatter.write_str("The diagnostic upload exceeds LogShare limits."),
            Self::InvalidRequest => formatter.write_str("The diagnostic upload is invalid."),
        }
    }
}
impl std::error::Error for LogShareError {}
