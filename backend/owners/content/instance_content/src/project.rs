// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{ContentIndex, IndexSession, Sha1, Target, UpdateKey};
use axlauncher_domain::content::{Platform, ProjectRef};
use tokio_util::sync::CancellationToken;

use crate::{
    RemoteCoverage, curseforge, database, icons, modrinth,
    ports::{CurseForgeCatalog, IconSource, ModrinthCatalog},
};

pub struct ProjectRefresh {
    pub project: ProjectRef,
    pub target: Option<Target>,
    pub hashes: Vec<Sha1>,
}

pub async fn refresh_with_ports(
    index: &ContentIndex,
    request: ProjectRefresh,
    modrinth: Option<&impl ModrinthCatalog>,
    curseforge: &impl CurseForgeCatalog,
    icons: &impl IconSource,
    stop: &CancellationToken,
) -> Option<RemoteCoverage> {
    let ProjectRefresh {
        project,
        target,
        hashes,
    } = request;
    let key = project.clone();
    let (sha1, checks) = database(index.clone(), move |session| {
        let Some(sha1) = session.project_match(&key)? else {
            return Ok(None);
        };
        let checks = project_checks(&session, &key, target.as_ref(), &hashes)?;
        Ok(Some((sha1, checks)))
    })
    .await
    .ok()??;
    let platform = project.platform()?;
    let fetched = fetch(modrinth, curseforge, project, sha1, checks, platform);
    let (record, versions, checks) = tokio::select! {
        biased;
        () = stop.cancelled() => return None,
        result = fetched => result?,
    };
    let icon = match record.icon_url.as_deref() {
        Some(url) => icons::fetch(icons, url, stop).await.ok(),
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

fn project_checks(
    index: &IndexSession<'_>,
    project: &ProjectRef,
    target: Option<&Target>,
    hashes: &[Sha1],
) -> Result<Vec<UpdateKey>, axlauncher_content_index::IndexError> {
    let mut keys: std::collections::BTreeSet<_> =
        index.project_updates(project)?.into_iter().collect();
    let Some(target) = target else {
        return Ok(keys.into_iter().collect());
    };
    let installed_matches = index.installed_matches(hashes)?;
    keys.extend(
        hashes
            .iter()
            .zip(installed_matches)
            .filter_map(|(sha1, installed)| {
                let installed = installed?;
                (installed.project == *project).then(|| {
                    UpdateKey::new(
                        installed.project,
                        target.for_installed(installed.channel),
                        sha1,
                    )
                })
            }),
    );
    Ok(keys.into_iter().collect())
}

async fn fetch(
    modrinth: Option<&impl ModrinthCatalog>,
    curseforge: &impl CurseForgeCatalog,
    project: ProjectRef,
    sha1: Sha1,
    checks: Vec<UpdateKey>,
    platform: Platform,
) -> Option<super::ProjectReplacement> {
    match platform {
        Platform::Modrinth => modrinth::fetch_project(modrinth?, project, sha1, checks)
            .await
            .ok(),
        Platform::CurseForge => {
            let targets = checks.into_iter().map(|key| key.target).collect();
            curseforge::fetch_project(curseforge, project, targets).await
        }
    }
}
