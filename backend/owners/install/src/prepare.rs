//! File plans, progress and local readiness shared by installation and launch.

use std::path::Path;

use axlauncher_download_spi::{DownloadOutcome, MissingFile};
use axlauncher_launch::version::{AssetIndex, Version};
use axlauncher_launch::{Target, classpath};
use axlauncher_network::verify;
use axlauncher_network_spi::FetchError;
use axlauncher_storage::{AssetPath, GameDir, GameLayout, VersionPath};
use serde::{Deserialize, Serialize};

use crate::assets::{self, AssetIndexDocument};

/// The phase and file counts a caller can display during installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum Progress {
    Version,
    Loader,
    Java,
    RuntimeFiles { processed: usize, total: usize },
    Processors,
    CheckingFiles,
    Downloading { processed: usize, total: usize },
    Finishing,
}

/// The outcome of preparing files absent from a version's game tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    pub requested: usize,
    pub written: usize,
    pub failures: Vec<String>,
}

impl Prepared {
    pub fn is_complete(&self) -> bool {
        self.failures.is_empty()
    }
}

/// Why an asset index could not be used.
#[derive(Debug)]
pub enum PrepareError {
    AssetIndex { id: String, source: FetchError },
    AssetIndexUnreadable { id: String, reason: String },
}

impl std::fmt::Display for PrepareError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AssetIndex { id, source } => {
                write!(formatter, "cannot fetch asset index {id}: {source}")
            }
            Self::AssetIndexUnreadable { id, reason } => {
                write!(formatter, "cannot read asset index {id}: {reason}")
            }
        }
    }
}

impl std::error::Error for PrepareError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::AssetIndex { source, .. } => Some(source),
            Self::AssetIndexUnreadable { .. } => None,
        }
    }
}

pub fn parse_index(index: &AssetIndex, bytes: &[u8]) -> Result<AssetIndexDocument, PrepareError> {
    if let Some(hash) = &index.sha1
        && !verify(bytes, hash)
    {
        return Err(index_error(index, "SHA-1 mismatch"));
    }
    AssetIndexDocument::parse(bytes).map_err(|error| index_error(index, error))
}

/// Reads the index Minecraft will use from a shared tree, where modpacks can
/// replace an index under the same ID. Axolotl's own cache verifies the digest.
pub fn parse_local_index(
    game_root: &GameDir,
    index: &AssetIndex,
    bytes: &[u8],
) -> Result<AssetIndexDocument, PrepareError> {
    if matches!(game_root.layout(), GameLayout::Minecraft { .. }) {
        return parse_unverified_minecraft_index(index, bytes);
    }
    parse_index(index, bytes)
}

#[axlauncher_attributes::compat(
    reason = "External .minecraft modpacks and launchers can replace a shared asset index in place without updating assetIndex.sha1",
    remove_when = "Unverified asset index overrides in shared .minecraft roots are dropped"
)]
fn parse_unverified_minecraft_index(
    index: &AssetIndex,
    bytes: &[u8],
) -> Result<AssetIndexDocument, PrepareError> {
    AssetIndexDocument::parse(bytes).map_err(|error| index_error(index, error))
}

pub fn index_error(index: &AssetIndex, reason: impl ToString) -> PrepareError {
    PrepareError::AssetIndexUnreadable {
        id: index.id.clone(),
        reason: reason.to_string(),
    }
}

/// Counts and names file outcomes from a download pass.
pub fn summarise(outcomes: &[DownloadOutcome]) -> Prepared {
    let failures: Vec<_> = outcomes
        .iter()
        .filter_map(|outcome| {
            let reason = outcome.result.as_ref().err()?;
            Some(format!("{}: {reason}", outcome.path.display()))
        })
        .collect();
    Prepared {
        requested: outcomes.len(),
        written: outcomes.len() - failures.len(),
        failures,
    }
}

/// Downloadable files absent from the game tree.
pub fn outstanding(
    game_root: &GameDir,
    version: &Version,
    index: &AssetIndexDocument,
    target: &Target,
    staged_client: Option<&Path>,
) -> Vec<MissingFile> {
    missing_files(game_root, version, index, target, false, staged_client)
}

fn missing_files(
    game_root: &GameDir,
    version: &Version,
    index: &AssetIndexDocument,
    target: &Target,
    include_local: bool,
    staged_client: Option<&Path>,
) -> Vec<MissingFile> {
    let mut files: Vec<_> = [
        assets::client_jar(game_root, version, staged_client),
        assets::log_config(game_root, version),
    ]
    .into_iter()
    .flatten()
    .collect();
    files.extend(assets::missing_library_files(
        game_root,
        &version.libraries,
        target,
        include_local,
    ));
    files.extend(assets::missing_assets(game_root, index));
    files
}

/// Readiness requires downloaded files and flat asset copies; loader callers
/// reject a version whose processor pass did not finish.
pub fn check_local_files(
    game_root: &GameDir,
    game_directory: &Path,
    version: &Version,
    target: &Target,
) -> Result<(), String> {
    if matches!(game_root.layout(), GameLayout::Minecraft { .. }) {
        check_minecraft_classpath(game_root, version, target)?;
    }
    let index = local_index(game_root, version.asset_index.as_ref())?;
    let missing = missing_files(game_root, version, &index, target, true, None);
    if let Some(file) = missing.first() {
        return Err(format!(
            "{} required game file(s) are missing or incomplete. First: {}",
            missing.len(),
            file.path.display()
        ));
    }
    check_flat_asset_copies(game_root, game_directory, version, &index)
}

#[axlauncher_attributes::compat(
    reason = "Pre-1.7.3 versions fail at runtime if flat virtual or resources asset copies are missing",
    remove_when = "Minecraft versions prior to 1.7.3 are dropped"
)]
fn check_flat_asset_copies(
    game_root: &GameDir,
    game_directory: &Path,
    version: &Version,
    index: &AssetIndexDocument,
) -> Result<(), String> {
    if let Some(asset_index) = &version.asset_index
        && let Some((path, _)) =
            assets::missing_flat_copies(game_root, game_directory, &asset_index.id, index).next()
    {
        return Err(format!(
            "A required game asset is missing or incomplete: {}",
            path.display()
        ));
    }
    Ok(())
}

fn check_minecraft_classpath(
    game: &GameDir,
    version: &Version,
    target: &Target,
) -> Result<(), String> {
    let client = game.version_path(version.jar_id(), VersionPath::ClientJar);
    if !client.is_file() {
        return Err(format!("No client jar at {}.", client.display()));
    }
    if let Some(path) =
        classpath::first_missing_library(game.libraries(), &version.libraries, target)
    {
        return Err(format!("No required library at {}.", path.display()));
    }
    Ok(())
}

fn local_index(
    game_root: &GameDir,
    index: Option<&AssetIndex>,
) -> Result<AssetIndexDocument, String> {
    let Some(index) = index else {
        return Ok(AssetIndexDocument::default());
    };
    let path = game_root.asset_path(AssetPath::Index(&index.id));
    let bytes =
        std::fs::read(&path).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    parse_local_index(game_root, index, &bytes).map_err(|error| error.to_string())
}

/// Prepares the instance-local asset copies after its shared game is installed.
pub fn prepare_instance_assets(
    game: &GameDir,
    directory: &Path,
    version: &str,
) -> Result<(), String> {
    let version = axlauncher_launch::chain::load_resolved(game, version)
        .map_err(|error| error.to_string())?;
    let Some(asset_index) = version.asset_index.as_ref() else {
        return Ok(());
    };
    let index = local_index(game, Some(asset_index))?;
    let failures = assets::materialise_flat(game, directory, &asset_index.id, &index);
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Could not prepare instance assets: {}",
            failures.join("; ")
        ))
    }
}
