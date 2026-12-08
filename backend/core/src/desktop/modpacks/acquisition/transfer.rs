// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{cmp::Reverse, path::Path};

use axlauncher_download_spi::{DEFAULT_CONCURRENCY, DownloadJob, FileDownloader};
use axlauncher_modpack::Download;
use axlauncher_worker::Cancellation;
use futures::{StreamExt, stream};

use super::{ManualFilePrompt, ModpackPackState, StagedPack, offer_manual};

pub(super) async fn download_remaining(
    pack: &mut StagedPack,
    downloader: &impl FileDownloader,
    concurrency: usize,
    cancellation: &Cancellation,
    report: &impl Fn(ModpackPackState),
) -> Result<(), String> {
    let mut remaining = std::mem::take(&mut pack.remaining);
    let total = remaining.len();
    let limit = std::num::NonZeroUsize::new(concurrency)
        .map_or(DEFAULT_CONCURRENCY, std::num::NonZeroUsize::get);
    if cancellation.is_cancelled() {
        return Err("Modpack installation cancelled.".to_owned());
    }
    let directory = pack.staging.directory();
    let files = pack.plan.downloads();
    let size = |index: usize| files[index].size_hint().unwrap_or(0);
    remaining.sort_by_key(|&index| Reverse(size(index)));
    let total_bytes = remaining
        .iter()
        .copied()
        .map(size)
        .fold(0u64, u64::saturating_add);
    let mut jobs = stream::iter(remaining.into_iter().map(|index| async move {
        let result = if cancellation.is_cancelled() {
            Err("Modpack installation cancelled.".to_owned())
        } else {
            acquire(downloader, directory, &files[index]).await
        };
        (index, result)
    }))
    .buffer_unordered(limit);
    let report_progress = |processed, done_bytes| {
        report(ModpackPackState::Downloading {
            processed,
            total,
            done_bytes,
            total_bytes,
        })
    };
    report_progress(0, 0);
    let mut done_bytes = 0u64;
    let mut processed = 0;
    let mut failure = None;
    while let Some((index, result)) = jobs.next().await {
        if cancellation.is_cancelled() {
            continue;
        }
        match result {
            Ok(file) => pack.manual.extend(file),
            Err(error) => {
                pack.remaining.push(index);
                failure.get_or_insert(error);
            }
        }
        processed += 1;
        done_bytes = done_bytes.saturating_add(size(index));
        report_progress(processed, done_bytes);
    }
    if cancellation.is_cancelled() {
        return Err("Modpack installation cancelled.".to_owned());
    }
    failure.map_or(Ok(()), Err)
}

async fn acquire(
    downloader: &impl FileDownloader,
    directory: &Path,
    file: &Download,
) -> Result<Option<ManualFilePrompt>, String> {
    let destination = directory.join(file.path());
    if file.urls().is_empty() {
        return offer_manual(file, None);
    }
    match download(downloader, &destination, file).await {
        Ok(()) => Ok(None),
        Err(error) => offer_manual(file, Some(error)),
    }
}

async fn download(
    downloader: &impl FileDownloader,
    destination: &Path,
    file: &Download,
) -> Result<(), String> {
    let sources: Vec<_> = file.urls().iter().map(String::as_str).collect();
    let job = DownloadJob {
        sources: &sources,
        destination,
        sha1: file.sha1(),
        sha1_alternatives: &[],
        size: file.size_hint(),
        mode: axlauncher_download_spi::DownloadMode::ModpackFile,
    };
    downloader
        .download(job, file.extra_digest())
        .await
        .map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/core/src/desktop/modpacks/acquisition/transfer.rs"]
mod mode_tests;
