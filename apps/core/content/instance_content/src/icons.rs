// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::cell::RefCell;

use axlauncher_content_index::{
    ContentIndex, IndexError, IndexSession, PreparedIcon, ProjectRef, Sha1,
};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use super::{
    database,
    ports::{IconError, IconSource},
};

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
    let Ok(projects) = database(index.clone(), move |session| {
        pending_icons(&session, &hashes)
    })
    .await
    else {
        return;
    };
    refresh(index, source, &projects, stop).await;
}

fn pending_icons(
    session: &IndexSession<'_>,
    hashes: &[Sha1],
) -> Result<Vec<(ProjectRef, String)>, IndexError> {
    let mut projects: Vec<_> = session
        .cached_projects(hashes)?
        .into_iter()
        .filter_map(|project| Some((project.reference, project.icon_url?)))
        .collect();
    let needed = session.icon_needs(&projects)?;
    projects.retain(|(project, _)| needed.contains(project));
    Ok(projects)
}

async fn refresh(
    index: &ContentIndex,
    source: &impl IconSource,
    projects: &[(ProjectRef, String)],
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
    project: &(ProjectRef, String),
    stop: &CancellationToken,
) {
    let (project, url) = project;
    if let Ok(icon) = fetch(source, url, stop).await {
        let (project, url) = (project.clone(), url.clone());
        let _ = database(index.clone(), move |session| {
            session.store_icon(&project, &url, icon)
        })
        .await;
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/content/instance_content/src/icons.rs"]
mod tests;
