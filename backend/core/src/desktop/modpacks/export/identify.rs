// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The catalog identity of the files a pack carries, read from the content index.
//!
//! A content refresh keeps each instance's digests and catalog matches current,
//! so an export reuses them instead of reading files or searching catalogs.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use axlauncher_content_index::{
    Cache, CatalogMatch, ContentIndex, ContentPath, ProviderMatches, ScanFile, Sha1, unix_nanos,
};
use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};
use axlauncher_domain::pack::{PackLock, PackPath};
use axlauncher_download_spi::PackOrigins;
use axlauncher_modpack::export::{CurseForgeIds, ExportError, ModrinthFile};
use axlauncher_scheduler_backend::Cancellation;
use axlauncher_spi::modrinth::{Version, VersionId};
use axlauncher_storage::DataDir;
use url::Url;

use super::ModpackExportError;
use crate::desktop::content::ContentInstance;
use crate::desktop::content_catalog::modrinth_service::DesktopModrinth;

/// The cached catalog references of one instance file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Identity {
    pub(super) sha1: Sha1,
    pub(super) modrinth: Option<VersionRef>,
    pub(super) curseforge: Option<CurseForgeIds>,
}

/// One file whose identity is read, by its on-disk and enabled names.
pub(super) struct LocalFile<'a> {
    pub(super) disk_name: &'a str,
    pub(super) path: Option<&'a PackPath>,
    pub(super) size: u64,
    pub(super) modified: Option<SystemTime>,
}

/// The local state that names each file's catalog sources.
pub(super) struct LocalSources {
    cache: Cache,
    index: ContentIndex,
    lock: Option<PackLock>,
}

impl LocalSources {
    /// Reads the instance's content cache and pack lock.
    pub(super) fn read(data: &DataDir, content: &ContentInstance) -> std::io::Result<Self> {
        let lock = axlauncher_state::profile::read_pack_lock(content.directory())
            .ok()
            .flatten();
        Ok(Self {
            cache: content.read_cache()?,
            index: ContentIndex::new(data),
            lock,
        })
    }

    /// Each file's identity, or `None` when no current digest or source is cached.
    pub(super) fn identify(
        &self,
        files: &[LocalFile<'_>],
        warnings: &mut Vec<String>,
    ) -> Vec<Option<Identity>> {
        let digests: Vec<Option<Sha1>> = files.iter().map(|file| self.digest(file)).collect();
        let hashes: Vec<Sha1> = digests.iter().flatten().cloned().collect();
        let mut matches = self.matches(&hashes, warnings).into_iter();
        files
            .iter()
            .zip(digests)
            .map(|(file, digest)| {
                let sha1 = digest?;
                let matched = matches.next().unwrap_or_default();
                self.identity(file, sha1, matched)
            })
            .collect()
    }

    fn digest(&self, file: &LocalFile<'_>) -> Option<Sha1> {
        axlauncher_state::profile::content_kind(file.disk_name)?;
        let path = ContentPath::new(file.disk_name.to_owned()).ok()?;
        let modified = file.modified.and_then(unix_nanos)?;
        ScanFile::new(path, file.size, Some(modified), None).cached_hash(&self.cache)
    }

    fn matches(&self, hashes: &[Sha1], warnings: &mut Vec<String>) -> Vec<ProviderMatches> {
        if hashes.is_empty() {
            return Vec::new();
        }
        let read = self
            .index
            .session()
            .and_then(|session| session.provider_matches(hashes));
        read.unwrap_or_else(|error| {
            warnings.push(format!("The content index could not be read: {error}"));
            Vec::new()
        })
    }

    fn identity(
        &self,
        file: &LocalFile<'_>,
        sha1: Sha1,
        matched: ProviderMatches,
    ) -> Option<Identity> {
        let locked = file.path.and_then(|path| self.locked(path, &sha1));
        let from_lock = |platform| {
            locked
                .clone()
                .filter(|(project, _)| project.platform() == Some(platform))
                .map(|(project, version)| CatalogMatch {
                    project,
                    version,
                    file: None,
                })
        };
        let modrinth = matched.modrinth.or_else(|| from_lock(Platform::Modrinth));
        let curseforge = matched
            .curseforge
            .or_else(|| from_lock(Platform::CurseForge));
        let identity = Identity {
            sha1,
            modrinth: modrinth.map(|matched| matched.version),
            curseforge: curseforge.as_ref().and_then(curseforge_ids),
        };
        (identity.modrinth.is_some() || identity.curseforge.is_some()).then_some(identity)
    }

    fn locked(&self, path: &PackPath, sha1: &Sha1) -> Option<(ProjectRef, VersionRef)> {
        let locked = self.lock.as_ref()?.files.get(path)?;
        if !locked.sha1.eq_ignore_ascii_case(sha1.as_str()) {
            return None;
        }
        locked.origin.clone()
    }
}

fn curseforge_ids(matched: &CatalogMatch) -> Option<CurseForgeIds> {
    Some(CurseForgeIds {
        project: matched.project.id().parse().ok()?,
        file: matched.version.id().parse().ok()?,
    })
}

/// Reads the download and SHA-512 of every Modrinth version file a pack lists.
pub(super) fn modrinth_files(
    identities: &[Option<Identity>],
    stop: &Cancellation,
) -> Result<BTreeMap<Sha1, ModrinthFile>, ModpackExportError> {
    let wanted: BTreeMap<Sha1, &str> = identities
        .iter()
        .flatten()
        .filter_map(|identity| Some((identity.sha1.clone(), identity.modrinth.as_ref()?.id())))
        .collect();
    if wanted.is_empty() {
        return Ok(BTreeMap::new());
    }
    let ids: Vec<VersionId> = wanted
        .values()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|id| VersionId::new(id).ok())
        .collect();
    let versions = read_versions(ids, stop)?;
    Ok(wanted
        .keys()
        .filter_map(|sha1| Some((sha1.clone(), modrinth_file(&versions, sha1)?)))
        .collect())
}

fn read_versions(
    ids: Vec<VersionId>,
    stop: &Cancellation,
) -> Result<Vec<Version>, ModpackExportError> {
    let stop = stop.clone();
    let read = crate::desktop::on_current_runtime(async move {
        tokio::select! {
            biased;
            () = stop.cancelled() => None,
            versions = DesktopModrinth.get_versions_batched(&ids) => Some(versions),
        }
    })
    .map_err(|error| ModpackExportError::Catalog(error.to_string()))?;
    match read {
        None => Err(ExportError::Cancelled.into()),
        Some(Ok(versions)) => Ok(versions),
        Some(Err(error)) => Err(ModpackExportError::Catalog(error.to_string())),
    }
}

fn modrinth_file(versions: &[Version], sha1: &Sha1) -> Option<ModrinthFile> {
    versions
        .iter()
        .flat_map(|version| &version.files)
        .find_map(|file| {
            let matches = file
                .hashes
                .sha1
                .as_deref()
                .is_some_and(|hash| hash.eq_ignore_ascii_case(sha1.as_str()));
            let url = Url::parse(&file.url).ok()?;
            let sha512 = file.hashes.sha512.clone()?;
            (matches && PackOrigins::Modrinth.allows(&url, false)).then(|| ModrinthFile {
                sha1: sha1.as_str().to_owned(),
                sha512: sha512.to_ascii_lowercase(),
                downloads: vec![url],
            })
        })
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/core/src/desktop/modpacks/export/identify.rs"]
mod tests;
