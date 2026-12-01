// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{ContentIndex, Platform, ProjectRef, Sha1, Target};
use axlauncher_storage::DataDir;
use axlauncher_worker::modrinth::DesktopModrinth;
use tokio::runtime::Builder;
use tokio_util::sync::CancellationToken;

use crate::desktop::curseforge::DesktopCurseForge;

use super::{
    ContentFailure, ContentInstance, RefreshOutcome, RemoteCoverage, curseforge, icons,
    listing::{game_target, read_profile},
    modrinth,
    ports::{CurseForgeCatalog, ModrinthCatalog, ModrinthPort, ProjectImages},
    targets,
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
    let sha1 = index.project_match(&project).ok()??;
    let mut targets = index.project_targets(&project).ok()?;
    add_instance_target(
        &index,
        &sha1,
        profile
            .game()
            .and_then(|game| targets::target(&game_target(game))),
        &mut targets,
    );
    let platform = project.platform()?;
    let catalog = match platform {
        Platform::Modrinth => Some(DesktopModrinth::new(data).ok()?),
        Platform::CurseForge => None,
    };
    let _lease = catalog.as_ref().map(DesktopModrinth::hold);
    let modrinth = catalog.as_ref().map(ModrinthPort);
    let fetched = fetch(
        modrinth.as_ref(),
        &DesktopCurseForge,
        project,
        sha1,
        targets,
        platform,
    );
    let (record, versions, checks) = tokio::select! {
        biased;
        () = stop.cancelled() => return None,
        result = fetched => result?,
    };
    let icon = match record.icon_url.as_deref() {
        Some(url) => Some(icons::fetch(&ProjectImages, url, stop).await.ok()?),
        None => None,
    };
    if stop.is_cancelled() {
        return None;
    }
    index
        .replace_project(&record, &versions, &checks, icon)
        .ok()?;
    Some(match platform {
        Platform::Modrinth => RemoteCoverage::Modrinth,
        Platform::CurseForge => RemoteCoverage::Complete,
    })
}

fn add_instance_target(
    index: &ContentIndex,
    sha1: &Sha1,
    target: Option<Target>,
    existing: &mut Vec<Target>,
) {
    let Some(target) = target else {
        return;
    };
    let installed = index
        .describe(std::slice::from_ref(sha1), None)
        .ok()
        .and_then(|mut entries| entries.pop()?.installed);
    let target = installed.map_or(target.clone(), |version| {
        target.for_installed(version.channel)
    });
    if !existing.contains(&target) {
        existing.push(target);
    }
}

async fn fetch(
    modrinth: Option<&impl ModrinthCatalog>,
    curseforge: &impl CurseForgeCatalog,
    project: ProjectRef,
    sha1: Sha1,
    targets: Vec<Target>,
    platform: Platform,
) -> Option<super::ProjectReplacement> {
    match platform {
        Platform::Modrinth => modrinth::fetch_project(modrinth?, project, sha1, targets)
            .await
            .ok(),
        Platform::CurseForge => curseforge::fetch_project(curseforge, project, targets).await,
    }
}
