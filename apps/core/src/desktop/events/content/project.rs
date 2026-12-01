// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{Cache, ContentIndex, Platform, ProjectRef};
use axlauncher_instance_content::{ProjectRefresh, refresh_with_ports};
use axlauncher_storage::DataDir;
use axlauncher_worker::modrinth::DesktopModrinth;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::desktop::curseforge::DesktopCurseForge;

use super::{
    ContentFailure, ContentInstance, RefreshOutcome, RemoteCoverage,
    adapters::{ModrinthPort, ProjectImages, spawn_remote},
    listing::{cached_mods, content_target, read_profile},
};

pub(super) fn start(
    data: DataDir,
    instance: ContentInstance,
    project: ProjectRef,
    stop: CancellationToken,
) -> oneshot::Receiver<RefreshOutcome> {
    let unavailable = RefreshOutcome::Failed(ContentFailure::ProjectUnavailable);
    spawn_remote(unavailable, move || async move {
        refresh_on_worker(data, instance, project, &stop)
            .await
            .map_or(unavailable, RefreshOutcome::Completed)
    })
}

async fn refresh_on_worker(
    data: DataDir,
    instance: ContentInstance,
    project: ProjectRef,
    stop: &CancellationToken,
) -> Option<RemoteCoverage> {
    let index = ContentIndex::new(&data);
    let profile = read_profile(&instance).ok()?;
    let target = content_target(&profile);
    let cache = Cache::read(instance.directory()).ok()?;
    let hashes = cached_mods(&cache)
        .filter_map(|(_, row, _)| row.sha1.clone())
        .collect();
    let catalog = match project.platform()? {
        Platform::Modrinth => Some(DesktopModrinth::new(data).ok()?),
        Platform::CurseForge => None,
    };
    let _lease = catalog.as_ref().map(DesktopModrinth::hold);
    let modrinth = catalog.as_ref().map(ModrinthPort);
    refresh_with_ports(
        &index,
        ProjectRefresh {
            project,
            target,
            hashes,
        },
        modrinth.as_ref(),
        &DesktopCurseForge,
        &ProjectImages,
        stop,
    )
    .await
}
