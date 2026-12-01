// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::cell::RefCell;

use axlauncher_content_index::{ContentIndex, PreparedIcon, ProjectRecord, Sha1};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use super::ports::{IconError, IconSource};

static DOWNLOADS: Semaphore = Semaphore::const_new(4);

pub(super) async fn fetch(
    source: &impl IconSource,
    url: &str,
    stop: &CancellationToken,
) -> Result<PreparedIcon, IconError> {
    let _permit = tokio::select! {
        biased;
        () = stop.cancelled() => return Err(IconError::Unavailable),
        permit = DOWNLOADS.acquire() => permit.expect("icon semaphore remains open"),
    };
    let response = tokio::select! {
        biased;
        () = stop.cancelled() => return Err(IconError::Unavailable),
        response = source.icon(url) => response,
    };
    match response {
        Ok(bytes) => Ok(PreparedIcon::from_bytes(bytes)),
        Err(IconError::Refused) => Ok(PreparedIcon::Refused),
        Err(error) => Err(error),
    }
}

pub(super) async fn refresh_for_hashes(
    index: &ContentIndex,
    source: &impl IconSource,
    hashes: Vec<Sha1>,
    stop: &CancellationToken,
) {
    let lookup = index.clone();
    let Ok(Ok(projects)) =
        tokio::task::spawn_blocking(move || lookup.cached_projects(&hashes)).await
    else {
        return;
    };
    refresh(index, source, &projects, stop).await;
}

async fn refresh(
    index: &ContentIndex,
    source: &impl IconSource,
    projects: &[ProjectRecord],
    stop: &CancellationToken,
) {
    let pending = RefCell::new(projects.iter());
    let next = || pending.borrow_mut().next();
    // The catalog thread polls borrowed icon requests together without requiring Send.
    let work = || async {
        while let Some(project) = next() {
            cache_icon(index, source, project, stop).await;
        }
    };
    tokio::join!(work(), work(), work(), work());
}

async fn cache_icon(
    index: &ContentIndex,
    source: &impl IconSource,
    project: &ProjectRecord,
    stop: &CancellationToken,
) {
    let Some(url) = &project.icon_url else {
        return;
    };
    if !index.icon_needs(&project.reference, url).unwrap_or(false) {
        return;
    }
    if let Ok(icon) = fetch(source, url, stop).await {
        let _ = index.store_icon(&project.reference, url, icon);
    }
}

#[cfg(test)]
#[path = "../../../../../../tests/apps/core/src/desktop/events/content/icons.rs"]
mod tests;
