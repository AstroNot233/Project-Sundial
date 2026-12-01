// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{ContentIndex, IndexSession, Platform, ProjectRef, Sha1, Target};
use tokio_util::sync::CancellationToken;

use crate::{
    RemoteCoverage, curseforge, database, icons, modrinth,
    ports::{CurseForgeCatalog, IconSource, ModrinthCatalog},
};

pub async fn refresh_with_ports(
    index: &ContentIndex,
    project: ProjectRef,
    target: Option<Target>,
    modrinth: Option<&impl ModrinthCatalog>,
    curseforge: &impl CurseForgeCatalog,
    icons: &impl IconSource,
    stop: &CancellationToken,
) -> Option<RemoteCoverage> {
    let key = project.clone();
    let (sha1, targets) = database(index.clone(), move |session| {
        let Some(sha1) = session.project_match(&key)? else {
            return Ok(None);
        };
        let mut targets = session.project_targets(&key)?;
        add_instance_target(&session, &sha1, target, &mut targets);
        Ok(Some((sha1, targets)))
    })
    .await
    .ok()??;
    let platform = project.platform()?;
    let fetched = fetch(modrinth, curseforge, project, sha1, targets, platform);
    let (record, versions, checks) = tokio::select! {
        biased;
        () = stop.cancelled() => return None,
        result = fetched => result?,
    };
    let icon = match record.icon_url.as_deref() {
        Some(url) => Some(icons::fetch(icons, url, stop).await.ok()?),
        None => None,
    };
    if stop.is_cancelled() {
        return None;
    }
    database(index.clone(), move |session| {
        session.replace_project(&record, &versions, &checks, icon)
    })
    .await
    .ok()?;
    Some(match platform {
        Platform::Modrinth => RemoteCoverage::Modrinth,
        Platform::CurseForge => RemoteCoverage::Complete,
    })
}

fn add_instance_target(
    index: &IndexSession<'_>,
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
