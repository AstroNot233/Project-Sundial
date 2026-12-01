// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{ContentIndex, Platform, ProjectRef};
use axlauncher_instance_content::{ProjectRefresh, refresh_with_ports, targets};
use axlauncher_storage::DataDir;
use axlauncher_worker::modrinth::DesktopModrinth;
use tokio::runtime::Builder;
use tokio_util::sync::CancellationToken;

use crate::desktop::curseforge::DesktopCurseForge;

use super::{
    ContentFailure, ContentInstance, RefreshOutcome, RemoteCoverage,
    adapters::{ModrinthPort, ProjectImages},
    listing::{cached_entries, game_target, read_profile},
};

pub(super) fn refresh(
    data: DataDir,
    instance: ContentInstance,
    project: ProjectRef,
    stop: CancellationToken,
) -> RefreshOutcome {
    let outcome = Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()
        .and_then(|runtime| runtime.block_on(refresh_on_worker(data, instance, project, &stop)));
    if stop.is_cancelled() {
        return RefreshOutcome::Canceled;
    }
    outcome.map_or(
        RefreshOutcome::Failed(ContentFailure::ProjectUnavailable),
        RefreshOutcome::Completed,
    )
}

async fn refresh_on_worker(
    data: DataDir,
    instance: ContentInstance,
    project: ProjectRef,
    stop: &CancellationToken,
) -> Option<RemoteCoverage> {
    let index = ContentIndex::new(&data);
    let profile = read_profile(&instance).ok()?;
    let target = profile
        .game()
        .and_then(|game| targets::target(&game_target(game)));
    let hashes = cached_entries(&instance)
        .ok()?
        .into_iter()
        .filter_map(|entry| entry.sha1)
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
