// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Native instances and launcher-private data in a registered Minecraft tree.

mod content;
mod discovery;
mod identification;
mod mutations;
mod publication;
mod root;
mod sidecar;
mod upgrade;
mod version_document;

pub use content::ContentLocation;
pub use discovery::{Discovery, Instance, SettingsState, discover};
pub use identification::{Game, Loader, LoaderKind};
pub use mutations::{FolderEdits, record_playtime};
pub use publication::{StagedInstance, check_writable_tree};
pub use root::{validate_root, validate_workspace};
pub use sidecar::{Playtime, SettingChange, Settings, SidecarError};
pub use upgrade::{NativePackSource, NativePackUpgrade};

fn version_directory(
    game: &axlauncher_storage::GameDir,
    folder: &str,
) -> std::io::Result<std::path::PathBuf> {
    if !axlauncher_domain::is_version_id(folder) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Enter a valid Minecraft version folder name.",
        ));
    }
    let directory = game.versions().join(folder);
    if !axlauncher_storage::is_real_directory(&directory.symlink_metadata()?) {
        return Err(std::io::ErrorKind::NotADirectory.into());
    }
    Ok(directory)
}
