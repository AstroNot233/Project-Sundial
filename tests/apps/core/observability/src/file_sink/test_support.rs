// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use jiff::tz::{Offset, TimeZone};
use jiff::{Timestamp, ZonedDateTime};
use tracing_subscriber::layer::SubscriberExt as _;

use super::{FileSinkConfig, FileSinkHandle, ManualClock, ShutdownReport, layer_with_metrics};
use crate::Metrics;

pub(super) fn zoned(instant: &str, zone: TimeZone) -> ZonedDateTime {
    instant
        .parse::<Timestamp>()
        .expect("test instant")
        .to_zoned_datetime(zone)
}

pub(super) fn utc_plus_eight() -> TimeZone {
    TimeZone::get("Asia/Shanghai")
        .unwrap_or_else(|_| TimeZone::fixed(Offset::from_hours(8).expect("valid offset")))
}

pub(super) fn with_sink(
    config: FileSinkConfig,
    clock: Arc<ManualClock>,
    body: impl FnOnce(&FileSinkHandle),
) -> (FileSinkHandle, ShutdownReport) {
    let (handle, report, _) = with_sink_and_metrics(config, clock, body);
    (handle, report)
}

pub(super) fn with_sink_and_metrics(
    config: FileSinkConfig,
    clock: Arc<ManualClock>,
    body: impl FnOnce(&FileSinkHandle),
) -> (FileSinkHandle, ShutdownReport, Metrics) {
    let metrics = Metrics::default();
    let (layer, handle) = layer_with_metrics(config, clock, metrics.clone())
        .expect("the test file sink should start");
    let subscriber = tracing_subscriber::registry().with(layer);
    tracing::subscriber::with_default(subscriber, || body(&handle));
    let report = handle.shutdown(Duration::from_secs(5));
    (handle, report, metrics)
}

pub(super) fn files_under(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    collect(root, root, &mut files);
    files.sort();
    files
}

fn collect(root: &Path, directory: &Path, files: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(metadata) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if metadata.is_dir() {
            collect(root, &path, files);
        } else if metadata.is_file() {
            let relative = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            files.push(relative);
        }
    }
}

pub(super) fn read_file(root: &Path, relative: &str) -> String {
    std::fs::read_to_string(root.join(relative))
        .unwrap_or_else(|error| panic!("read {relative}: {error}"))
}

pub(super) fn lines(text: &str) -> Vec<&str> {
    text.lines().filter(|line| !line.is_empty()).collect()
}

pub(super) fn path(root: &Path, relative: &str) -> PathBuf {
    root.join(relative)
}
