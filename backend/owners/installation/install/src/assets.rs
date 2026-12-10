// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The game files a version document names that the game root does not hold.
//!
//! Planning is separate from downloading: the planners only read the
//! filesystem and return what is absent or the wrong size, so they run without
//! a network and are tested against a fixture directory.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use axlauncher_download_spi::MissingFile;
use axlauncher_launch::natives::classifier_download;
use axlauncher_launch::rules::{self, Target};
use axlauncher_launch::version::{Artifact, Library};
use axlauncher_storage::{AssetPath, GameDir, VersionPath};
use serde::Deserialize;

/// How many leading hash characters select an asset object's directory.
const OBJECT_PREFIX_LEN: usize = 2;

/// Where Mojang serves asset objects, as the asset index format defines them.
const ASSET_OBJECT_BASE: &str = "https://resources.download.minecraft.net";

/// The asset index document, reduced to what an install reads.
///
/// Most indexes only list hashed objects. Two older shapes additionally ask for
/// a flat tree the game reads by plain path: `virtual` (1.7–1.8) wants it under
/// `assets/virtual/<index id>`, and `map_to_resources` (1.5 and older) wants it
/// under `resources/`. Both flags are part of the document, so the decision is
/// read rather than guessed from a version number.
#[axlauncher_attributes::compat_scope]
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct AssetIndexDocument {
    objects: BTreeMap<String, AssetObject>,
    #[compat(
        reason = "Minecraft 1.6 to 1.7.2 asset indexes set virtual=true to materialize a flat tree under assets/virtual",
        remove_when = "Minecraft versions prior to 1.7.3 are dropped"
    )]
    #[serde(default, rename = "virtual")]
    pub virtual_map: bool,
    #[compat(
        reason = "Pre-1.6 asset indexes set map_to_resources=true to materialize a flat tree under resources/",
        remove_when = "Minecraft versions prior to 1.6 are dropped"
    )]
    #[serde(default)]
    pub map_to_resources: bool,
}

impl AssetIndexDocument {
    /// Where the flat tree belongs, when the index asks for one.
    ///
    /// Read from the raw key names, because both are spelled with underscores
    /// in the document and would otherwise need aliases on every field.
    #[axlauncher_attributes::compat(
        reason = "Minecraft 1.7.2 and older read assets by plain relative path from a reconstructed flat directory",
        remove_when = "Minecraft versions prior to 1.7.3 are dropped"
    )]
    pub fn flat_root(
        &self,
        game_root: &GameDir,
        game_directory: &Path,
        index_id: &str,
    ) -> Option<PathBuf> {
        if self.virtual_map {
            return Some(game_root.asset_path(AssetPath::Virtual(index_id)));
        }
        if self.map_to_resources {
            return Some(game_root.asset_path(AssetPath::Resources(game_directory)));
        }
        None
    }
}

/// One object in an asset index.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct AssetObject {
    hash: String,
    size: u64,
}

impl AssetIndexDocument {
    /// The document encoded in `bytes`, as Mojang publishes it.
    pub fn parse(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let index: Self = serde_json::from_slice(bytes)?;
        index.validate_flat_paths()?;
        Ok(index)
    }

    #[axlauncher_attributes::compat(
        reason = "Pre-1.7.3 flat asset indexes materialize logical asset keys as filesystem paths",
        remove_when = "Minecraft versions prior to 1.7.3 are dropped"
    )]
    fn validate_flat_paths(&self) -> Result<(), serde_json::Error> {
        if (self.virtual_map || self.map_to_resources)
            && let Some(name) = self
                .objects
                .keys()
                .find(|name| name.contains(['\\', ':']) || relative_file_path(name).is_none())
        {
            return Err(serde::de::Error::custom(format!(
                "invalid flat asset path {name:?}"
            )));
        }
        Ok(())
    }

    /// Each asset name and the object it maps to.
    fn objects(&self) -> impl Iterator<Item = (&str, &AssetObject)> {
        self.objects
            .iter()
            .map(|(name, object)| (name.as_str(), object))
    }
}

/// The library artifacts `libraries` names for `target` that are absent or the
/// wrong size under `game_root`.
///
/// The list includes jars that are never classpath entries, such as the native
/// classifier archives a modern manifest declares: the game still needs them
/// extracted, so an install that skipped them would leave `natives/` empty.
pub fn missing_libraries(
    game_root: &GameDir,
    libraries: &[Library],
    target: &Target,
) -> Vec<MissingFile> {
    missing_library_files(game_root, libraries, target, false)
}

pub(crate) fn missing_library_files(
    game_root: &GameDir,
    libraries: &[Library],
    target: &Target,
    include_local: bool,
) -> Vec<MissingFile> {
    let root = game_root.libraries();
    let mut destinations = std::collections::HashSet::new();
    libraries
        .iter()
        .filter(|library| rules::library_applies(library, target))
        .flat_map(|library| {
            let regular = library.download().and_then(|artifact| {
                let relative = relative_file_path(&artifact.path)?;
                Some((root.join(relative), artifact))
            });
            let classifier = legacy_classifier_archive(game_root, library, target);
            regular.into_iter().chain(classifier)
        })
        .filter_map(|(path, artifact)| {
            // An artifact whose stated URL is empty is produced on this machine,
            // not downloaded: a loader's patched client jar is written there by
            // its processors. Planning a fetch for it would fail every install.
            if !include_local && artifact.url.as_deref() == Some("") {
                return None;
            }
            (missing_artifact(&path, &artifact) && destinations.insert(path.clone())).then(|| {
                MissingFile {
                    mode: axlauncher_download_spi::DownloadMode::Batch,
                    // An artifact without a URL stays in the plan, so the download
                    // reports it instead of the plan hiding it.
                    url: artifact.url.clone().unwrap_or_default(),
                    path,
                    sha1: artifact.sha1.clone(),
                    sha1_alternatives: artifact.sha1_alternatives,
                    digest: None,
                    size: artifact.size,
                }
            })
        })
        .collect()
}

fn missing_artifact(path: &Path, artifact: &Artifact) -> bool {
    if needs_download(path, artifact.size) {
        return true;
    }
    fails_alternative_sha1(path, artifact)
}

#[axlauncher_attributes::compat(
    reason = "Pre-1.19 manifests declare native archives through library.natives and downloads.classifiers",
    remove_when = "Minecraft versions prior to 1.19 and loaders using legacy natives maps are dropped"
)]
fn legacy_classifier_archive(
    game_root: &GameDir,
    library: &Library,
    target: &Target,
) -> Option<(PathBuf, Artifact)> {
    let artifact = classifier_download(library, target)?;
    let relative = relative_file_path(&artifact.path)?;
    let archive = game_root.native_classifier_archive(relative, artifact.sha1.as_deref());
    Some((archive, artifact))
}

#[axlauncher_attributes::compat(
    reason = "Forge v1 inline installers supply multiple candidate SHA-1 checksums instead of a single artifact digest",
    remove_when = "Forge v1 inline installer support (pre-1.12.2 build 2851) is dropped"
)]
fn fails_alternative_sha1(path: &Path, artifact: &Artifact) -> bool {
    if artifact.sha1_alternatives.is_empty() {
        return false;
    }
    !axlauncher_storage::open_for_read(path)
        .and_then(|file| {
            axlauncher_network::verify_reader_any(
                file,
                artifact.sha1.as_deref(),
                &artifact.sha1_alternatives,
            )
        })
        .unwrap_or(false)
}

/// A manifest file path that stays inside its destination directory.
fn relative_file_path(relative: &str) -> Option<&Path> {
    let path = Path::new(relative);
    (!relative.is_empty()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_))))
    .then_some(path)
}

/// The client jar a version downloads, when its document names one.
///
/// A loader profile usually names the vanilla jar it runs from; writing it
/// under that jar's own folder is what makes the profile launchable without the
/// vanilla version having been installed separately.
pub fn client_jar(
    game_root: &GameDir,
    version: &axlauncher_launch::version::Version,
    staged_client: Option<&Path>,
) -> Option<MissingFile> {
    let download = version.downloads.as_ref()?.client.as_ref()?;
    let path = staged_client.map_or_else(
        || game_root.version_path(version.jar_id(), VersionPath::ClientJar),
        Path::to_path_buf,
    );
    needs_download(&path, download.size).then(|| MissingFile {
        mode: axlauncher_download_spi::DownloadMode::Batch,
        url: download.url.clone(),
        path,
        sha1: download.sha1.clone(),
        digest: None,
        sha1_alternatives: Vec::new(),
        size: download.size,
    })
}

/// The logging configuration the game's JVM arguments point at.
///
/// The document names it by id under `log_configs`, which is where the
/// argument this build assembles looks for it.
pub fn log_config(
    game_root: &GameDir,
    version: &axlauncher_launch::version::Version,
) -> Option<MissingFile> {
    let client = version.logging.as_ref()?.client.as_ref()?;
    let path = game_root.version_path(&client.file.id, VersionPath::LogConfig);
    needs_download(&path, client.file.size).then(|| MissingFile {
        mode: axlauncher_download_spi::DownloadMode::Batch,
        url: client.file.url.clone(),
        path,
        sha1: client.file.sha1.clone(),
        digest: None,
        sha1_alternatives: Vec::new(),
        size: client.file.size,
    })
}

/// The asset objects `index` names that are absent or the wrong size under
/// `game_root`. Multiple names for the same object share a single download.
pub fn missing_assets(game_root: &GameDir, index: &AssetIndexDocument) -> Vec<MissingFile> {
    let mut hashes = HashSet::new();
    index
        .objects()
        .filter_map(|(_, object)| {
            let prefix = object.hash.get(..OBJECT_PREFIX_LEN)?;
            let hash = &object.hash;
            if !hashes.insert(hash) {
                return None;
            }
            let path = game_root.asset_object(hash)?;
            needs_download(&path, Some(object.size)).then(|| MissingFile {
                mode: axlauncher_download_spi::DownloadMode::MinecraftAsset,
                url: format!("{ASSET_OBJECT_BASE}/{prefix}/{hash}"),
                path,
                sha1: Some(hash.clone()),
                digest: None,
                sha1_alternatives: Vec::new(),
                size: Some(object.size),
            })
        })
        .collect()
}

/// Whether `path` is absent or has a size other than `expected_size`.
///
/// A present file with no expected size counts as complete: there is nothing to
/// compare against.
fn needs_download(path: &Path, expected_size: Option<u64>) -> bool {
    let existing = fs::metadata(path)
        .ok()
        .filter(fs::Metadata::is_file)
        .map(|metadata| metadata.len());
    match (existing, expected_size) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(size), Some(expected)) => size != expected,
    }
}

/// Destinations that still need a copy of an object from the asset store.
#[axlauncher_attributes::compat(
    reason = "Minecraft 1.7.2 and older require hashed objects copied into a flat virtual or resources tree",
    remove_when = "Minecraft versions prior to 1.7.3 are dropped"
)]
pub fn missing_flat_copies<'index>(
    game_root: &GameDir,
    game_directory: &Path,
    index_id: &str,
    index: &'index AssetIndexDocument,
) -> impl Iterator<Item = (PathBuf, &'index str)> {
    let root = index.flat_root(game_root, game_directory, index_id);
    index.objects().filter_map(move |(name, object)| {
        let path = root
            .as_ref()?
            .join(name.replace('/', std::path::MAIN_SEPARATOR_STR));
        needs_download(&path, Some(object.size)).then_some((path, object.hash.as_str()))
    })
}

/// Reconstructs the version's flat asset copies from its verified objects.
#[axlauncher_attributes::compat(
    reason = "Materialize flat virtual and resources asset trees for pre-1.7.3 Minecraft asset indexes",
    remove_when = "Minecraft versions prior to 1.7.3 are dropped"
)]
pub fn materialise_flat(
    game: &GameDir,
    directory: &Path,
    id: &str,
    index: &AssetIndexDocument,
) -> Vec<String> {
    const MAX_FLAT_FAILURES: usize = 8;
    let mut failures = Vec::new();
    for (destination, hash) in missing_flat_copies(game, directory, id, index) {
        let Some(source) = game.asset_object(hash) else {
            continue;
        };
        let result = std::fs::read(source)
            .and_then(|bytes| axlauncher_storage::write_atomic(&destination, &bytes));
        if let Err(error) = result
            && failures.len() < MAX_FLAT_FAILURES
        {
            failures.push(format!("{}: {error}", destination.display()));
        }
    }
    failures
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/installation/install/src/assets/tests.rs"]
mod tests;
