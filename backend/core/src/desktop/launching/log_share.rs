// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::diagnostics::{self, RunReport};
use axlauncher_crash_analysis::{Candidate, Limits, RedactionCounts, select};
pub use axlauncher_log_share::{Insights, LogId, UploadedFile};
use axlauncher_log_share::{LogShare, LogShareError, MetadataEntry, Upload, UploadFile, Uploaded};
use axlauncher_network::{DnsResolution, auth::AuthHttp};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

type ClientCache = Mutex<Option<Arc<LogShare<AuthHttp>>>>;
type Redactions = BTreeMap<String, RedactionCounts>;
static DOH: ClientCache = Mutex::new(None);
static SYSTEM: ClientCache = Mutex::new(None);
static HISTORY: Mutex<Vec<UploadRecord>> = Mutex::new(Vec::new());

#[derive(Clone)]
pub struct UploadRecord {
    uploaded: Uploaded,
}
impl UploadRecord {
    pub fn id(&self) -> &LogId {
        &self.uploaded.id
    }
    pub fn url(&self) -> &str {
        self.uploaded.url.as_str()
    }
    pub fn is_deletable(&self) -> bool {
        self.uploaded.token.is_some() && !self.uploaded.deduplicated
    }
    pub fn requires_file_selection(&self) -> bool {
        self.uploaded.requires_file_selection
    }
    pub fn files(&self) -> &[UploadedFile] {
        &self.uploaded.files
    }
}

/// Only a freshly prepared preview can be consumed by an upload request.
pub struct UploadPreview {
    upload: Upload,
    counts: RedactionCounts,
}
impl UploadPreview {
    pub fn files(&self) -> impl Iterator<Item = (&str, usize)> {
        self.upload
            .files
            .iter()
            .map(|file| (file.name.as_str(), file.content.len()))
    }
    pub fn counts(&self) -> RedactionCounts {
        self.counts
    }
    pub fn metadata(&self) -> impl Iterator<Item = (&str, &str)> {
        self.upload.metadata.iter().filter_map(|entry| {
            entry
                .visible
                .then_some((entry.key.as_str(), entry.value.as_str()?))
        })
    }
    pub fn source(&self) -> &str {
        &self.upload.source
    }
    pub fn content(&self, name: &str) -> Option<&str> {
        self.upload
            .files
            .iter()
            .find(|file| file.name == name)
            .map(|file| file.content.as_str())
    }
}

fn client() -> Result<Arc<LogShare<AuthHttp>>, LogShareError> {
    let dns = axlauncher_worker::dns_resolution();
    let cache = match dns {
        DnsResolution::Doh => &DOH,
        DnsResolution::System => &SYSTEM,
    };
    let mut cache = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(client) = &*cache {
        return Ok(Arc::clone(client));
    }
    let transport = AuthHttp::desktop(dns).map_err(|_| LogShareError::Transport)?;
    let client = Arc::new(LogShare::new(transport));
    *cache = Some(Arc::clone(&client));
    Ok(client)
}

async fn prepare_request(report: &RunReport) -> Result<UploadPreview, String> {
    let limits = client()
        .map_err(|error| error.to_string())?
        .limits()
        .await
        .map_err(|error| error.to_string())?;
    let (files, redactions) = candidates(report)?;
    let mut upload = Upload {
        files: Vec::new(),
        metadata: metadata(report),
        source: concat!("axolotl/", env!("CARGO_PKG_VERSION")).to_owned(),
    };
    fit_upload(&mut upload, &files, &limits).map_err(|error| error.to_string())?;
    let mut counts = RedactionCounts::default();
    for file in &upload.files {
        if let Some(redacted) = redactions.get(&file.name) {
            counts.tokens += redacted.tokens;
            counts.user_paths += redacted.user_paths;
            counts.ips += redacted.ips;
            counts.player += redacted.player;
        }
    }
    Ok(UploadPreview { upload, counts })
}

fn candidates(report: &RunReport) -> Result<(Vec<Candidate>, Redactions), String> {
    let entries = diagnostics::export::redacted_files(report, |name| {
        name.starts_with("logs/") || name == "analysis.json"
    })?;
    let mut redactions = BTreeMap::new();
    let files = entries
        .into_iter()
        .map(|(entry, counts)| {
            let priority = match entry.name.as_str() {
                "logs/crash-report.txt" => 0,
                "logs/console.log" => 1,
                "logs/hs-err.log" => 2,
                "logs/latest.log" => 3,
                _ => 4,
            };
            redactions.insert(entry.name.clone(), counts);
            Candidate {
                name: entry.name,
                content: entry.content,
                priority,
            }
        })
        .collect::<Vec<_>>();
    Ok((files, redactions))
}

fn fit_upload(
    upload: &mut Upload,
    candidates: &[Candidate],
    limits: &axlauncher_log_share::Limits,
) -> Result<(), LogShareError> {
    let files = limits.max_files.min(200);
    let mut bytes = limits
        .max_total_bytes
        .min(20 * 1024 * 1024)
        .min(limits.max_request_body_bytes);
    loop {
        upload.files = select(candidates, Limits { files, bytes })
            .into_iter()
            .filter(|file| {
                file.name != "analysis.json"
                    || serde_json::from_str::<serde_json::Value>(&file.content).is_ok()
            })
            .map(|file| UploadFile {
                name: file.name,
                content: file.content,
            })
            .collect();
        match axlauncher_log_share::validate_body_size(upload, limits.max_request_body_bytes) {
            Err(LogShareError::TooLarge) if !upload.files.is_empty() && bytes > 1 => bytes /= 2,
            result => return result,
        }
    }
}

fn metadata(report: &RunReport) -> Vec<MetadataEntry> {
    let finding_ids = report
        .analysis()
        .primary
        .iter()
        .chain(&report.analysis().secondary)
        .map(|finding| finding.id)
        .collect::<Vec<_>>();
    [
        ("launcher", env!("CARGO_PKG_VERSION").to_owned()),
        ("minecraft", report.share_version()),
        ("os", std::env::consts::OS.to_owned()),
        ("findings", <[_]>::join(&finding_ids, ",")),
    ]
    .into_iter()
    .map(|(key, value)| MetadataEntry {
        key: key.to_owned(),
        label: key.to_owned(),
        value: serde_json::Value::String(value),
        visible: true,
    })
    .collect()
}

async fn upload_request(preview: UploadPreview) -> Result<UploadRecord, String> {
    let uploaded = client()
        .map_err(|error| error.to_string())?
        .upload(&preview.upload)
        .await
        .map_err(|error| error.to_string())?;
    let record = UploadRecord { uploaded };
    let mut history = HISTORY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    remember_upload(&mut history, &record);
    Ok(record)
}

fn remember_upload(history: &mut Vec<UploadRecord>, record: &UploadRecord) {
    if record.is_deletable() || !history.iter().any(|previous| previous.id() == record.id()) {
        history.retain(|previous| previous.id() != record.id());
        history.push(record.clone());
    }
}

pub fn history() -> Vec<UploadRecord> {
    HISTORY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

pub fn record(id: &LogId) -> Option<UploadRecord> {
    HISTORY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|record| record.id() == id)
        .cloned()
}

async fn delete_request(ids: &[LogId]) -> Result<(), String> {
    let records = history()
        .into_iter()
        .filter(|record| ids.contains(record.id()))
        .collect::<Vec<_>>();
    if records.len() != ids.len() {
        return Err("Upload record is no longer available.".to_owned());
    }
    for record in records {
        delete_one(record).await?;
    }
    Ok(())
}

async fn delete_one(record: UploadRecord) -> Result<(), String> {
    let token = record
        .uploaded
        .token
        .as_ref()
        .ok_or("A deduplicated upload cannot be deleted from this session.")?;
    let result = client()
        .map_err(|error| error.to_string())?
        .delete(token, std::slice::from_ref(record.id()))
        .await
        .map_err(|error| error.to_string())?;
    if !result.deleted.contains(record.id()) {
        return Err(result
            .failed
            .first()
            .map(|failure| failure.message.clone())
            .unwrap_or_else(|| "LogShare did not confirm deletion.".to_owned()));
    }
    HISTORY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .retain(|previous| previous.id() != record.id());
    Ok(())
}

async fn insights_request(record: &UploadRecord, file: &str) -> Result<Insights, String> {
    if record.requires_file_selection()
        && !record
            .files()
            .iter()
            .any(|candidate| candidate.name == file)
    {
        return Err("Select a file from this upload.".to_owned());
    }
    client()
        .map_err(|error| error.to_string())?
        .insights(record.id(), file)
        .await
        .map_err(|error| error.to_string())
}

pub fn prepare(report: &RunReport) -> Result<UploadPreview, String> {
    crate::desktop::on_worker(prepare_request(report)).map_err(|error| error.to_string())?
}
pub fn upload(preview: UploadPreview) -> Result<UploadRecord, String> {
    crate::desktop::on_worker(upload_request(preview)).map_err(|error| error.to_string())?
}
pub fn delete(ids: &[LogId]) -> Result<(), String> {
    crate::desktop::on_worker(delete_request(ids)).map_err(|error| error.to_string())?
}
pub fn insights(record: &UploadRecord, file: &str) -> Result<Insights, String> {
    crate::desktop::on_worker(insights_request(record, file)).map_err(|error| error.to_string())?
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/launching/log_share.rs"]
mod tests;
