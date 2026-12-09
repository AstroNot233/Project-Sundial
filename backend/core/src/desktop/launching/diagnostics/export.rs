// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::RunReport;
use axlauncher_crash_analysis::RedactionCounts;
use axlauncher_launch::artifacts::{BundleEntry, write_bundle};
use std::path::Path;

pub fn export(report: &RunReport, destination: &Path) -> Result<(), String> {
    let mut entries = redacted_files(report, |_| true)?
        .into_iter()
        .map(|(entry, _)| entry)
        .collect::<Vec<_>>();
    entries.push(manifest()?);
    write_bundle(destination, &entries).map_err(|error| error.to_string())
}

pub(in crate::desktop) fn redacted_files(
    report: &RunReport,
    include: impl Fn(&str) -> bool,
) -> Result<Vec<(BundleEntry, RedactionCounts)>, String> {
    let mut entries = report
        .entries
        .iter()
        .filter(|entry| include(&entry.name))
        .map(|entry| redact_entry(report, entry))
        .collect::<Result<Vec<_>, _>>()?;
    if include("analysis.json") {
        let analysis = BundleEntry {
            name: "analysis.json".to_owned(),
            content: serde_json::to_string(&report.analysis).map_err(|error| error.to_string())?,
        };
        entries.push(redact_entry(report, &analysis)?);
    }
    Ok(entries)
}

fn redact_entry(
    report: &RunReport,
    entry: &BundleEntry,
) -> Result<(BundleEntry, RedactionCounts), String> {
    let mut counts = RedactionCounts::default();
    let content = if entry.name.ends_with(".json") {
        let mut value: serde_json::Value =
            serde_json::from_str(&entry.content).map_err(|error| error.to_string())?;
        redact_json(&report.redactor, &mut value, &mut counts);
        serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?
    } else {
        redact(&report.redactor, &entry.content, &mut counts)
    };
    let name = if entry.name.starts_with("versions/") {
        redact(&report.redactor, &entry.name, &mut counts)
    } else {
        entry.name.clone()
    };
    Ok((BundleEntry { name, content }, counts))
}

fn manifest() -> Result<BundleEntry, String> {
    let created = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_secs();
    Ok(BundleEntry {
        name: "manifest.json".to_owned(),
        content: serde_json::json!({
            "formatVersion": 1,
            "launcherVersion": env!("CARGO_PKG_VERSION"),
            "createdUnixSeconds": created,
            "redaction": ["tokens", "user-paths", "ip-addresses", "player-identity"],
        })
        .to_string(),
    })
}

fn redact_json(
    redactor: &axlauncher_crash_analysis::Redactor,
    value: &mut serde_json::Value,
    counts: &mut RedactionCounts,
) {
    match value {
        serde_json::Value::String(text) => *text = redact(redactor, text, counts),
        serde_json::Value::Array(values) => values
            .iter_mut()
            .for_each(|value| redact_json(redactor, value, counts)),
        serde_json::Value::Object(values) => redact_object(redactor, values, counts),
        _ => {}
    }
}

fn redact_object(
    redactor: &axlauncher_crash_analysis::Redactor,
    values: &mut serde_json::Map<String, serde_json::Value>,
    counts: &mut RedactionCounts,
) {
    for (key, mut value) in std::mem::take(values) {
        if [
            "accessToken",
            "authToken",
            "refreshToken",
            "sessionToken",
            "clientId",
        ]
        .iter()
        .any(|credential| key.eq_ignore_ascii_case(credential))
        {
            counts.tokens += 1;
            value = serde_json::Value::String("[redacted]".to_owned());
        } else {
            redact_json(redactor, &mut value, counts);
        }
        values.insert(redact(redactor, &key, counts), value);
    }
}

fn redact(
    redactor: &axlauncher_crash_analysis::Redactor,
    text: &str,
    total: &mut RedactionCounts,
) -> String {
    let (text, counts) = redactor.redact(text);
    total.tokens += counts.tokens;
    total.user_paths += counts.user_paths;
    total.ips += counts.ips;
    total.player += counts.player;
    text
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/core/src/desktop/launching/diagnostics/export.rs"]
mod tests;
