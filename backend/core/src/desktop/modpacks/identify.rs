// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use axlauncher_content_index::{fingerprint_file, hash_file};
use axlauncher_domain::{
    content::{Platform, ProjectRef, VersionRef},
    pack::PackLink,
};
use axlauncher_modpack::{ModpackPlugin, PackError, PackSource};
use axlauncher_spi::{
    curseforge::{File, FileHash, MINECRAFT_GAME_ID},
    modrinth::{HashAlgorithm, HashLookup, ProjectKey},
};
use axlauncher_storage::DataDir;
use axlauncher_worker::{Cancellation, modrinth::DesktopModrinth};

use super::{ModpackInspectView, blocking};
use crate::desktop::{content_catalog::ProjectKind, curseforge::DesktopCurseForge};

pub(super) mod files;

const LOOKUP_TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Clone)]
pub(super) struct LocalArchive {
    path: PathBuf,
    original: ArchiveStamp,
    source: PackSource,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ArchiveStamp {
    size: u64,
    modified: SystemTime,
}

fn stamp(path: &Path) -> Option<ArchiveStamp> {
    let metadata = fs::metadata(path).ok()?;
    Some(ArchiveStamp {
        size: metadata.len(),
        modified: metadata.modified().ok()?,
    })
}

pub(super) fn inspect(path: PathBuf) -> Result<ModpackInspectView, PackError> {
    let original = stamp(&path);
    let pack = ModpackPlugin::builtin().inspect(&path)?;
    let local = original
        .filter(|stamp_before| Some(*stamp_before) == stamp(&path))
        .map(|original| LocalArchive {
            path,
            original,
            source: pack.source(),
        });
    Ok(ModpackInspectView::new(pack, local))
}

pub(super) async fn find_link(
    data: DataDir,
    archive: Option<LocalArchive>,
    options: BTreeSet<String>,
    cancel: Cancellation,
) -> Option<PackLink> {
    let archive = archive?;
    if archive.source == PackSource::MultiMc {
        return None;
    }
    let result = blocking(move || identify(data, archive, options, &cancel)).await;
    match result {
        Ok(Ok(link)) => link,
        Ok(Err(reason)) => {
            tracing::warn!(%reason, "could not identify a local modpack archive");
            None
        }
        Err(error) => {
            tracing::warn!(%error, "local modpack identification was interrupted");
            None
        }
    }
}

fn identify(
    data: DataDir,
    archive: LocalArchive,
    options: BTreeSet<String>,
    cancel: &Cancellation,
) -> Result<Option<PackLink>, String> {
    if stamp(&archive.path) != Some(archive.original) {
        return Ok(None);
    }
    let hashed =
        hash_file(&archive.path, || cancel.is_cancelled()).map_err(|error| error.to_string())?;
    let sha1 = hashed.sha1.to_string();
    let cancelled = || cancel.is_cancelled();
    let query = async {
        match archive.source {
            PackSource::Modrinth => match_modrinth(data, &sha1, hashed.size).await,
            PackSource::CurseForge => {
                let fingerprint =
                    fingerprint_file(&archive.path, Some(hashed.filtered_length), cancelled)
                        .map_err(|error| error.to_string())?;
                match_curseforge(fingerprint, &sha1, hashed.size).await
            }
            _ => Ok(None),
        }
    };
    let result = crate::desktop::on_worker(async {
        tokio::select! {
            biased;
            () = cancel.cancelled() => Ok(None),
            result = tokio::time::timeout(LOOKUP_TIMEOUT, query) => result.map_err(|error| error.to_string())?,
        }
    }).map_err(|error| error.to_string())??;
    if stamp(&archive.path) != Some(archive.original) {
        return Ok(None);
    }
    result
        .map(|matched| matched.into_link(sha1, options))
        .transpose()
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/modpacks/identify.rs"]
mod tests;

struct ArchiveMatch {
    project: ProjectRef,
    version: VersionRef,
    label: String,
    file_name: String,
}

impl ArchiveMatch {
    fn into_link(
        self,
        archive_sha1: String,
        options: BTreeSet<String>,
    ) -> Result<PackLink, String> {
        let link = PackLink {
            project: self.project,
            version: self.version,
            version_label: self.label,
            file_name: self.file_name,
            archive_sha1,
            options,
        };
        link.validate()?;
        Ok(link)
    }
}

async fn match_modrinth(
    data: DataDir,
    sha1: &str,
    size: u64,
) -> Result<Option<ArchiveMatch>, String> {
    use axlauncher_spi::modrinth::CatalogError;
    let service = DesktopModrinth::new(data).map_err(|error| error.to_string())?;
    let _lease = service.hold();
    let version = service
        .version_by_hash(HashLookup {
            algorithm: HashAlgorithm::Sha1,
            hash: sha1.to_owned(),
            version: None,
        })
        .await;
    let version = match version {
        Ok(version) => version,
        Err(CatalogError::NotFound) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let Some(file) = version.files.iter().find(|file| {
        file.size == size
            && file
                .hashes
                .sha1
                .as_deref()
                .is_some_and(|hash| hash.eq_ignore_ascii_case(sha1))
    }) else {
        return Ok(None);
    };
    let key = ProjectKey::new(version.project_id.clone()).map_err(|error| error.to_string())?;
    let project = service
        .get_project(key)
        .await
        .map_err(|error| error.to_string())?;
    if project.id != version.project_id || project.project_type != "modpack" {
        return Ok(None);
    }
    Ok(Some(ArchiveMatch {
        project: ProjectRef::new(Platform::Modrinth, project.id),
        version: VersionRef::new(Platform::Modrinth, version.id),
        label: version.version_number,
        file_name: file.filename.clone(),
    }))
}

async fn match_curseforge(
    fingerprint: u32,
    sha1: &str,
    size: u64,
) -> Result<Option<ArchiveMatch>, String> {
    let mut matches = DesktopCurseForge
        .match_fingerprints(&[fingerprint])
        .await
        .map_err(|error| error.to_string())?;
    let files = matches.remove(&fingerprint).unwrap_or_default();
    let mut candidates = files.iter().filter(|file| forge_match(file, sha1, size));
    let Some(file) = candidates.next() else {
        return Ok(None);
    };
    if candidates.any(|other| (other.mod_id, other.id) != (file.mod_id, file.id)) {
        return Ok(None);
    }
    let project = DesktopCurseForge
        .get_mod(file.mod_id)
        .await
        .map_err(|error| error.to_string())?;
    if project.id != file.mod_id
        || project.game_id != MINECRAFT_GAME_ID
        || project.class_id != Some(ProjectKind::Modpack.curseforge_class())
    {
        return Ok(None);
    }
    Ok(Some(ArchiveMatch {
        project: ProjectRef::new(Platform::CurseForge, file.mod_id),
        version: VersionRef::new(Platform::CurseForge, file.id),
        label: file.display_name.clone(),
        file_name: file.file_name.clone(),
    }))
}

fn forge_match(file: &File, sha1: &str, size: u64) -> bool {
    file.game_id == MINECRAFT_GAME_ID
        && file.is_server_pack != Some(true)
        && file.file_length == size
        && file
            .hashes
            .iter()
            .find(|hash| hash.algo == FileHash::SHA1)
            .is_none_or(|hash| hash.value.eq_ignore_ascii_case(sha1))
}
