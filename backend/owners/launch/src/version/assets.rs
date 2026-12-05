// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Asset index, flat legacy asset tree, and logging configuration resolution for [`Version`].

use std::path::{Path, PathBuf};
use std::{fs, io};

use axlauncher_attributes::compat;
use axlauncher_storage::{AssetPath, GameDir, VersionPath};

use super::Version;

impl Version {
    pub(crate) fn assets_index_id(&self) -> String {
        self.asset_index
            .as_ref()
            .map(|index| index.id.clone())
            .or_else(|| self.legacy_assets_id())
            .unwrap_or_else(|| self.id.clone())
    }

    #[compat(
        reason = "Historical or minimal custom manifests may omit assetIndex and only declare the flat assets string",
        remove_when = "Support for manifests without an assetIndex object is dropped"
    )]
    fn legacy_assets_id(&self) -> Option<String> {
        self.assets.clone()
    }

    /// The argument that points the game at its logging configuration.
    ///
    /// A document without logging needs no argument, and neither does one whose
    /// file has not been downloaded: the game then logs with its built-in default.
    pub(crate) fn logging_argument(&self, game_root: &GameDir) -> Option<String> {
        let client = self.logging.as_ref()?.client.as_ref()?;
        let path = game_root.version_path(&client.file.id, VersionPath::LogConfig);
        if !path.is_file() {
            return None;
        }
        Some(
            client
                .argument
                .replace("${path}", &path.display().to_string()),
        )
    }

    /// The flat asset tree the game reads by plain path, when the index asks for one.
    #[compat(
        reason = "Minecraft 1.7.2 and older read ${game_assets} from a reconstructed flat virtual or resources directory",
        remove_when = "Minecraft versions prior to 1.7.3 are dropped"
    )]
    pub(crate) fn flat_assets(
        game_root: &GameDir,
        game_directory: &Path,
        index_id: &str,
    ) -> Option<PathBuf> {
        let path = game_root.asset_path(AssetPath::Index(index_id));
        let bytes = std::fs::read(path).ok()?;
        let document: serde_json::Value = serde_json::from_slice(&bytes).ok()?;

        if document.get("virtual").and_then(serde_json::Value::as_bool) == Some(true) {
            return Some(game_root.asset_path(AssetPath::Virtual(index_id)));
        }
        if document
            .get("map_to_resources")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
        {
            return Some(game_root.asset_path(AssetPath::Resources(game_directory)));
        }
        None
    }
}

pub(super) fn minecraft_document(expected: &Path) -> io::Result<PathBuf> {
    let folder = expected.parent().ok_or(io::ErrorKind::InvalidInput)?;
    if !axlauncher_storage::is_real_directory(&folder.symlink_metadata()?) {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    match expected.symlink_metadata() {
        Ok(metadata) if metadata.is_file() => return Ok(expected.to_path_buf()),
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Expected a regular JSON file.",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        Err(error) => return Err(error),
    }
    single_renamed_json(folder)
}

#[compat(
    reason = "External .minecraft launchers and manual folder renames can leave a single <old>.json inside versions/<folder>",
    remove_when = "Support for externally renamed .minecraft folders with mismatched JSON filenames is dropped"
)]
fn single_renamed_json(folder: &Path) -> io::Result<PathBuf> {
    let mut document = None;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        let json = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
        if json && entry.file_type()?.is_file() && document.replace(path).is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Several JSON files match a renamed version.",
            ));
        }
    }
    document.ok_or_else(|| io::ErrorKind::NotFound.into())
}
