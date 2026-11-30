// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{ContentIndex, PreparedIcon, ProjectRecord, Sha1};
use tokio::{sync::Semaphore, task::JoinSet};
use tokio_util::sync::CancellationToken;

use crate::desktop::project_images::{ProjectImageError, project_image};

static DOWNLOADS: Semaphore = Semaphore::const_new(4);

pub(super) async fn fetch(
    url: &str,
    stop: &CancellationToken,
) -> Result<PreparedIcon, ProjectImageError> {
    let _permit = tokio::select! {
        biased;
        () = stop.cancelled() => return Err(ProjectImageError::TemporaryTransport("Content refresh canceled".into())),
        permit = DOWNLOADS.acquire() => permit.expect("icon semaphore remains open"),
    };
    let response = tokio::select! {
        biased;
        () = stop.cancelled() => return Err(ProjectImageError::TemporaryTransport("Content refresh canceled".into())),
        response = project_image(url.to_owned()) => response,
    };
    match response {
        Ok(bytes) => Ok(PreparedIcon::from_bytes(bytes)),
        Err(error)
            if error.retry_delay().is_none()
                && !matches!(error, ProjectImageError::Internal(_)) =>
        {
            Ok(PreparedIcon::Refused)
        }
        Err(error) => Err(error),
    }
}

pub(super) async fn refresh_for_hashes(
    index: &ContentIndex,
    hashes: Vec<Sha1>,
    stop: &CancellationToken,
) {
    let lookup = index.clone();
    let Ok(Ok(projects)) =
        tokio::task::spawn_blocking(move || lookup.cached_projects(&hashes)).await
    else {
        return;
    };
    refresh(index, &projects, stop).await;
}

async fn refresh(index: &ContentIndex, projects: &[ProjectRecord], stop: &CancellationToken) {
    let mut downloads = JoinSet::new();
    for project in projects {
        queue_icon(index, project, stop, &mut downloads);
    }
    while let Some(result) = downloads.join_next().await {
        let Ok(Some((project, url, icon))) = result else {
            continue;
        };
        let _ = index.store_icon(&project, &url, icon);
    }
}

type Download = Option<(axlauncher_content_index::ProjectRef, String, PreparedIcon)>;

fn queue_icon(
    index: &ContentIndex,
    project: &ProjectRecord,
    stop: &CancellationToken,
    downloads: &mut JoinSet<Download>,
) {
    let Some(url) = &project.icon_url else {
        return;
    };
    if !index.icon_needs(&project.reference, url).unwrap_or(false) {
        return;
    }
    let stop = stop.clone();
    let reference = project.reference.clone();
    let url = url.clone();
    downloads.spawn(async move {
        let icon = fetch(&url, &stop).await.ok()?;
        Some((reference, url, icon))
    });
}
