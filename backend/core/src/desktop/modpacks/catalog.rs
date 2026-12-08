// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use axlauncher_domain::{
    content::{Platform, ProjectRef, VersionRef},
    pack::PackLink,
};
use axlauncher_instance_content::operations::DownloadSource;
use axlauncher_spi::{
    curseforge::{File, MINECRAFT_GAME_ID},
    modrinth::{Version, VersionFile, VersionId},
};
use axlauncher_storage::DataDir;
use axlauncher_worker::modrinth::DesktopModrinth;

use crate::desktop::{
    content_catalog::{ProjectKind, Provider, VersionSummary},
    curseforge::DesktopCurseForge,
};

pub(super) mod latest;

#[derive(Clone)]
pub(super) enum Selection {
    Latest {
        provider: Provider,
        project_id: String,
    },
    Exact(CatalogPack),
}

impl Selection {
    pub(super) fn options(&self) -> Option<BTreeSet<String>> {
        match self {
            Self::Latest { .. } => None,
            Self::Exact(pack) => pack.preselected.clone(),
        }
    }
}

/// The chosen catalog release and an optional selection supplied by the caller.
#[derive(Clone)]
pub struct CatalogPack {
    pub provider: Provider,
    pub project_id: String,
    pub version_id: String,
    pub preselected: Option<BTreeSet<String>>,
}

pub(super) struct ArchiveSource {
    pub(super) link: PackLink,
    pub(super) file: DownloadSource,
}

pub(super) fn resolve<'a>(
    data: &'a DataDir,
    pack: &'a CatalogPack,
    signal: &'a axlauncher_worker::Cancellation,
) -> futures::future::BoxFuture<'a, Result<ArchiveSource, String>> {
    match pack.provider {
        Provider::Modrinth => {
            Box::pin(resolve_modrinth(data.clone(), pack.clone(), signal.clone()))
        }
        Provider::CurseForge => Box::pin(curseforge(pack)),
    }
}

async fn resolve_modrinth(
    data: DataDir,
    pack: CatalogPack,
    signal: axlauncher_worker::Cancellation,
) -> Result<ArchiveSource, String> {
    super::blocking(move || {
        crate::desktop::on_worker(async {
            tokio::select! {
                biased;
                () = signal.cancelled() => Err("Modpack installation cancelled.".to_owned()),
                result = modrinth(&data, &pack) => result,
            }
        })
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())?
}

async fn modrinth(data: &DataDir, pack: &CatalogPack) -> Result<ArchiveSource, String> {
    let service = DesktopModrinth::new(data.clone()).map_err(|error| error.to_string())?;
    let _lease = service.hold();
    let id = VersionId::new(pack.version_id.clone()).map_err(|error| error.to_string())?;
    let version = service
        .get_version(id)
        .await
        .map_err(|error| error.to_string())?;
    let file = modrinth_archive(pack, &version)?;
    archive_source(
        pack,
        Platform::Modrinth,
        version.version_number.clone(),
        file.filename.clone(),
        DownloadSource::modrinth(file),
    )
}

fn modrinth_archive<'a>(
    pack: &CatalogPack,
    version: &'a Version,
) -> Result<&'a VersionFile, String> {
    if version.project_id != pack.project_id || version.id != pack.version_id {
        return Err(
            "The Modrinth release does not belong to the selected project and version.".into(),
        );
    }
    let mut archives = version.files.iter().filter(|file| {
        file.filename
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("mrpack"))
    });
    let first = archives
        .next()
        .ok_or("The selected release has no .mrpack archive.")?;
    Ok(if first.primary {
        first
    } else {
        archives.find(|file| file.primary).unwrap_or(first)
    })
}

pub(super) fn has_archive(provider: Provider, release: &VersionSummary) -> bool {
    let extension = match provider {
        Provider::Modrinth => "mrpack",
        Provider::CurseForge => "zip",
    };
    release.files.iter().any(|file| {
        file.has_sha1()
            && file
                .name()
                .rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(extension))
    })
}

async fn curseforge(pack: &CatalogPack) -> Result<ArchiveSource, String> {
    let project_id: u32 = pack
        .project_id
        .parse()
        .map_err(|_| "Invalid CurseForge project ID.")?;
    let file_id: u32 = pack
        .version_id
        .parse()
        .map_err(|_| "Invalid CurseForge file ID.")?;
    let (project, file) = tokio::try_join!(
        DesktopCurseForge.get_mod(project_id),
        DesktopCurseForge.get_file(project_id, file_id)
    )
    .map_err(|error| error.to_string())?;
    if project.id != project_id
        || project.game_id != MINECRAFT_GAME_ID
        || project.class_id != Some(ProjectKind::Modpack.curseforge_class())
    {
        return Err("The selected CurseForge project is not a Minecraft modpack.".into());
    }
    check_curseforge_file(&file, project_id, file_id)?;
    archive_source(
        pack,
        Platform::CurseForge,
        file.display_name.clone(),
        file.file_name.clone(),
        DownloadSource::curseforge(&file),
    )
}

fn check_curseforge_file(file: &File, project: u32, version: u32) -> Result<(), String> {
    if file.game_id != MINECRAFT_GAME_ID
        || file.mod_id != project
        || file.id != version
        || file.is_server_pack == Some(true)
        || !file.is_available
    {
        return Err(
            "The selected CurseForge file is not an available client pack from this project."
                .into(),
        );
    }
    Ok(())
}

fn archive_source(
    pack: &CatalogPack,
    platform: Platform,
    label: String,
    name: String,
    file: Option<DownloadSource>,
) -> Result<ArchiveSource, String> {
    let file = file.ok_or("No verified download is available for this modpack archive.")?;
    let archive_sha1 = file
        .sha1
        .clone()
        .ok_or("The catalog did not provide a SHA-1 for this modpack archive.")?;
    let link = PackLink {
        project: ProjectRef::new(platform, &pack.project_id),
        version: VersionRef::new(platform, &pack.version_id),
        version_label: label,
        file_name: name,
        archive_sha1,
        options: BTreeSet::new(),
    };
    link.validate()?;
    Ok(ArchiveSource { link, file })
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/modpacks/catalog.rs"]
mod tests;
