// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Local digests and the catalog identity of the files a pack carries.

use std::collections::BTreeMap;
use std::path::Path;

use axlauncher_content_index::{
    ContentIndex, FullDigest, HashError, IndexSession, InstalledMatch, Sha1, fingerprint_file,
    hash_file_full,
};
use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};
use axlauncher_domain::pack::{PackLock, PackPath};
use axlauncher_download_spi::PackOrigins;
use axlauncher_modpack::export::{CurseForgeIds, ExportError};
use axlauncher_scheduler_backend::Cancellation;
use axlauncher_spi::curseforge::{self as forge, FileHash};
use axlauncher_spi::modrinth::{Batch, HashAlgorithm, HashBatch, Version, VersionFile, VersionId};
use axlauncher_storage::DataDir;
use url::Url;

use super::ModpackExportError;
use super::scan::Candidate;
use crate::desktop::content_catalog::modrinth_service::DesktopModrinth;
use crate::desktop::curseforge::DesktopCurseForge;

/// The providers one export asks about.
#[derive(Debug, Clone, Copy)]
pub(super) struct Needs {
    pub(super) modrinth: bool,
    pub(super) curseforge: bool,
}

/// One instance file with the digests a manifest needs.
pub(super) struct Hashed {
    pub(super) path: PackPath,
    pub(super) disabled: bool,
    pub(super) sha1: Sha1,
    pub(super) sha512: String,
    pub(super) size: u64,
    /// The file is a content archive a catalog can publish.
    pub(super) archive: bool,
    pub(super) fingerprint: Option<u32>,
}

/// The provider data that lets a manifest reference one file.
pub(super) struct Identity {
    pub(super) modrinth: Option<Url>,
    pub(super) curseforge: Option<CurseForgeIds>,
}

pub(super) fn hash(
    data: &DataDir,
    directory: &Path,
    files: &[Candidate],
    needs: Needs,
    stop: &Cancellation,
    report: &mut dyn FnMut(usize),
) -> Result<Vec<Hashed>, ModpackExportError> {
    let index = needs.curseforge.then(|| ContentIndex::new(data));
    let session = index.as_ref().and_then(|index| index.session().ok());
    let mut hashed = Vec::with_capacity(files.len());
    for (index, file) in files.iter().enumerate() {
        if stop.is_cancelled() {
            return Err(ExportError::Cancelled.into());
        }
        let mut name = file.path.as_str().to_owned();
        if file.disabled {
            name.push_str(".disabled");
        }
        let absolute = directory.join(&name);
        let canceled = || stop.is_cancelled();
        let digest = hash_file_full(&absolute, canceled).map_err(|error| match error {
            HashError::Canceled => ModpackExportError::from(ExportError::Cancelled),
            other => ModpackExportError::Preparation(format!("{name}: {other}")),
        })?;
        let archive = content_archive(&file.path, &name);
        let fingerprint = (needs.curseforge && archive)
            .then(|| fingerprint_of(&absolute, &digest, session.as_ref(), canceled))
            .flatten();
        hashed.push(Hashed {
            path: file.path.clone(),
            disabled: file.disabled,
            sha1: digest.sha1,
            sha512: digest.sha512,
            size: digest.size,
            archive,
            fingerprint,
        });
        report(index + 1);
    }
    Ok(hashed)
}

/// The CurseForge fingerprint for these bytes, from the cache or a second read.
fn fingerprint_of(
    absolute: &Path,
    digest: &FullDigest,
    session: Option<&IndexSession<'_>>,
    canceled: impl Fn() -> bool,
) -> Option<u32> {
    let cached = session.and_then(|session| session.fingerprint(&digest.sha1).ok().flatten());
    cached.or_else(|| fingerprint_file(absolute, Some(digest.filtered_length), canceled).ok())
}

pub(super) fn resolve(
    data: &DataDir,
    needs: Needs,
    lock: Option<&PackLock>,
    files: &[Hashed],
    stop: &Cancellation,
) -> (Vec<Option<Identity>>, Vec<String>) {
    let mut warnings = Vec::new();
    let cached = cached_matches(data, files, &mut warnings);
    let mut identities: Vec<Option<Identity>> = files.iter().map(|_| None).collect();
    let mut urls: BTreeMap<VersionRef, Vec<(usize, String)>> = BTreeMap::new();
    for (index, file) in files.iter().enumerate() {
        let origin = lock_origin(lock, file).or_else(|| {
            cached
                .get(index)
                .and_then(Option::as_ref)
                .map(|matched| (matched.project.clone(), matched.reference.clone()))
        });
        let Some((project, version)) = origin else {
            continue;
        };
        match project.platform() {
            Some(Platform::Modrinth) if needs.modrinth => {
                urls.entry(version)
                    .or_default()
                    .push((index, file.sha1.as_str().to_owned()));
            }
            Some(Platform::CurseForge) => {
                identities[index] = curseforge_ids(&project, &version).map(|ids| Identity {
                    modrinth: None,
                    curseforge: Some(ids),
                });
            }
            _ => {}
        }
    }
    if stop.is_cancelled() {
        return (identities, warnings);
    }
    let (modern, forgeable) = pending_files(&identities, files, needs);
    match remote(needs, urls, modern, forgeable, stop) {
        Ok(lookups) => {
            apply(&mut identities, &lookups, files);
            warnings.extend(lookups.failures);
        }
        Err(error) => warnings.extend([error]),
    }
    (identities, warnings)
}

pub(super) fn pending_files(
    identities: &[Option<Identity>],
    files: &[Hashed],
    needs: Needs,
) -> (Vec<(usize, String)>, Vec<(String, u64, u32)>) {
    let mut modern = Vec::new();
    let mut forgeable = Vec::new();
    for (index, file) in files.iter().enumerate() {
        if !file.archive {
            continue;
        }
        let known = identities[index].as_ref();
        let sha1 = file.sha1.as_str().to_owned();
        if needs.modrinth && known.is_none_or(|known| known.modrinth.is_none()) {
            modern.push((index, sha1.clone()));
        }
        let wants_ids = needs.curseforge && known.is_none_or(|known| known.curseforge.is_none());
        if let (true, Some(fingerprint)) = (wants_ids, file.fingerprint) {
            forgeable.push((sha1, file.size, fingerprint));
        }
    }
    (modern, forgeable)
}

fn apply(identities: &mut [Option<Identity>], lookups: &Lookups, files: &[Hashed]) {
    for (index, file) in files.iter().enumerate() {
        let sha1 = file.sha1.as_str();
        let modrinth = lookups.urls.get(sha1).cloned();
        let curseforge = lookups.curseforge.get(sha1).copied();
        identities[index] = match identities[index].take() {
            Some(identity) => Some(Identity {
                modrinth: identity.modrinth.or(modrinth),
                curseforge: identity.curseforge.or(curseforge),
            }),
            None => (modrinth.is_some() || curseforge.is_some()).then_some(Identity {
                modrinth,
                curseforge,
            }),
        };
    }
}

fn lock_origin(lock: Option<&PackLock>, file: &Hashed) -> Option<(ProjectRef, VersionRef)> {
    let locked = lock?.files.get(&file.path)?;
    if !locked.sha1.eq_ignore_ascii_case(file.sha1.as_str()) {
        return None;
    }
    locked.origin.clone()
}

fn cached_matches(
    data: &DataDir,
    files: &[Hashed],
    warnings: &mut Vec<String>,
) -> Vec<Option<InstalledMatch>> {
    let hashes: Vec<Sha1> = files.iter().map(|file| file.sha1.clone()).collect();
    if hashes.is_empty() {
        return Vec::new();
    }
    let matches = ContentIndex::new(data)
        .session()
        .and_then(|session| session.installed_matches(&hashes));
    match matches {
        Ok(matches) => matches,
        Err(error) => {
            warnings.push(format!("The content cache could not be read: {error}"));
            files.iter().map(|_| None).collect()
        }
    }
}

fn curseforge_ids(project: &ProjectRef, version: &VersionRef) -> Option<CurseForgeIds> {
    Some(CurseForgeIds {
        project: project.id().parse().ok()?,
        file: version.id().parse().ok()?,
    })
}

pub(super) fn content_archive(path: &PackPath, disk_name: &str) -> bool {
    const FOLDERS: [&str; 4] = ["mods", "resourcepacks", "shaderpacks", "datapacks"];
    const EXTENSIONS: [&str; 2] = ["jar", "zip"];
    let Some((folder, name)) = path.as_str().split_once('/') else {
        return false;
    };
    if !FOLDERS.contains(&folder) || name.contains('/') {
        return false;
    }
    let plain = disk_name.strip_suffix(".disabled").unwrap_or(disk_name);
    let name = plain.to_ascii_lowercase();
    EXTENSIONS
        .iter()
        .any(|extension| name.ends_with(&format!(".{extension}")))
}

#[derive(Default)]
struct Lookups {
    urls: BTreeMap<String, Url>,
    curseforge: BTreeMap<String, CurseForgeIds>,
    failures: Vec<String>,
}

fn remote(
    needs: Needs,
    urls: BTreeMap<VersionRef, Vec<(usize, String)>>,
    modern: Vec<(usize, String)>,
    forgeable: Vec<(String, u64, u32)>,
    stop: &Cancellation,
) -> Result<Lookups, String> {
    let stop = stop.clone();
    crate::desktop::on_current_runtime(async move {
        let mut lookups = Lookups::default();
        let work = lookups_for(needs, urls, modern, forgeable, &mut lookups);
        tokio::select! {
            biased;
            () = stop.cancelled() => {}
            () = work => {}
        }
        lookups
    })
    .map_err(|error| error.to_string())
}

async fn lookups_for(
    needs: Needs,
    urls: BTreeMap<VersionRef, Vec<(usize, String)>>,
    modern: Vec<(usize, String)>,
    forgeable: Vec<(String, u64, u32)>,
    lookups: &mut Lookups,
) {
    if needs.curseforge
        && !forgeable.is_empty()
        && DesktopCurseForge.is_configured()
        && let Err(error) = fingerprints(&forgeable, lookups).await
    {
        lookups
            .failures
            .extend([format!("CurseForge lookups failed: {error}")]);
    }
    if !needs.modrinth || (urls.is_empty() && modern.is_empty()) {
        return;
    }
    if let Err(error) = known_urls(&DesktopModrinth, &urls, lookups).await {
        lookups
            .failures
            .extend([format!("Modrinth version lookups failed: {error}")]);
    }
    if let Err(error) = hash_urls(&DesktopModrinth, &modern, lookups).await {
        lookups
            .failures
            .extend([format!("Modrinth file lookups failed: {error}")]);
    }
}

async fn known_urls(
    catalog: &DesktopModrinth,
    urls: &BTreeMap<VersionRef, Vec<(usize, String)>>,
    lookups: &mut Lookups,
) -> Result<(), String> {
    let ids: Vec<VersionId> = urls
        .keys()
        .filter_map(|reference| VersionId::new(reference.id()).ok())
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    for chunk in ids.chunks(Batch::<VersionId>::LIMIT) {
        let Ok(batch) = Batch::new(chunk.to_vec()) else {
            continue;
        };
        let versions = catalog
            .get_versions(batch)
            .await
            .map_err(|error| error.to_string())?;
        record_versions(lookups, &versions, urls);
    }
    Ok(())
}

fn record_versions(
    lookups: &mut Lookups,
    versions: &[Version],
    urls: &BTreeMap<VersionRef, Vec<(usize, String)>>,
) {
    let wanted: Vec<&String> = urls.values().flatten().map(|(_, sha1)| sha1).collect();
    for version in versions {
        for sha1 in wanted
            .iter()
            .filter(|sha1| version_file(version, sha1).is_some())
        {
            record(lookups, version, sha1);
        }
    }
}

async fn hash_urls(
    catalog: &DesktopModrinth,
    modern: &[(usize, String)],
    lookups: &mut Lookups,
) -> Result<(), String> {
    let hashes: Vec<String> = modern.iter().map(|(_, sha1)| sha1.clone()).collect();
    if hashes.is_empty() {
        return Ok(());
    }
    for chunk in hashes.chunks(Batch::<String>::LIMIT) {
        let Ok(batch) = Batch::new(chunk.to_vec()) else {
            continue;
        };
        let query = HashBatch {
            algorithm: HashAlgorithm::Sha1,
            hashes: batch,
        };
        let versions = catalog
            .versions_by_hash(query)
            .await
            .map_err(|error| error.to_string())?;
        for (sha1, version) in versions {
            record(lookups, &version, &sha1);
        }
    }
    Ok(())
}

fn version_file<'a>(version: &'a Version, sha1: &str) -> Option<&'a VersionFile> {
    version.files.iter().find(|file| {
        file.hashes
            .sha1
            .as_deref()
            .is_some_and(|hash| hash.eq_ignore_ascii_case(sha1))
    })
}

fn record(lookups: &mut Lookups, version: &Version, sha1: &str) {
    let Some(file) = version_file(version, sha1) else {
        return;
    };
    let Ok(url) = Url::parse(&file.url) else {
        return;
    };
    if !PackOrigins::Modrinth.allows(&url, false) {
        return;
    }
    lookups.urls.insert(sha1.to_owned(), url);
}

async fn fingerprints(
    forgeable: &[(String, u64, u32)],
    lookups: &mut Lookups,
) -> Result<(), String> {
    let fingerprints: Vec<u32> = forgeable
        .iter()
        .map(|(_, _, fingerprint)| *fingerprint)
        .collect();
    let mut matches = DesktopCurseForge
        .match_fingerprints(&fingerprints)
        .await
        .map_err(|error| error.to_string())?;
    for (sha1, size, fingerprint) in forgeable {
        let Some(entries) = matches.remove(fingerprint) else {
            continue;
        };
        let mut candidates = entries.iter().filter(|file| forge_match(file, sha1, *size));
        let Some(file) = candidates.next() else {
            continue;
        };
        if candidates.any(|other| (other.mod_id, other.id) != (file.mod_id, file.id)) {
            continue;
        }
        lookups.curseforge.insert(
            sha1.clone(),
            CurseForgeIds {
                project: file.mod_id,
                file: file.id,
            },
        );
    }
    Ok(())
}

fn forge_match(file: &forge::File, sha1: &str, size: u64) -> bool {
    file.is_available
        && file.file_length == size
        && file
            .hashes
            .iter()
            .find(|hash| hash.algo == FileHash::SHA1)
            .is_none_or(|hash| hash.value.eq_ignore_ascii_case(sha1))
}
