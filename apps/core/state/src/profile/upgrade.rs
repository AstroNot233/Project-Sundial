// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Copies and edits private instance staging before an upgrade is published.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use axlauncher_domain::is_portable_directory_name;
use axlauncher_storage::{
    DataDir, Document, InstanceFolderSnapshot, ManagedFile, copy_instance_folder, move_file,
    move_instance_folder, reserve_instance_move, write_atomic,
};

use super::{
    Game, Profile, ResourceKind, StagedProfile,
    folders::{current_directory, restore_after_move_failure},
    installation::set_ready,
    read, read_marker, save, toggle_state,
};

/// The source data read into private staging.
pub struct InstanceUpgradeSnapshot {
    directory: PathBuf,
    profile: Profile,
    tree: InstanceFolderSnapshot,
}

impl StagedProfile {
    /// Captures the selected profile and its data while the owner holds the source idle.
    pub fn copy_for_upgrade(
        &self,
        data: &DataDir,
        directory: &Path,
        expected: &Profile,
        name: String,
        game: Game,
    ) -> io::Result<(Profile, InstanceUpgradeSnapshot)> {
        let source = current_directory(data, directory, expected.id())?;
        let _lock = Document::Profile.lock(&source).map_err(io::Error::from)?;
        check_source(&source, expected)?;
        let tree = copy_instance_folder(&source, self.directory(), &exclusions(&source))?;
        check_source(&source, expected)?;
        let mut copy = Profile::new(name, Some(game));
        copy.instance.icon.clone_from(&expected.instance.icon);
        copy.memory = expected.memory;
        copy.source.clone_from(&expected.source);
        Ok((
            copy,
            InstanceUpgradeSnapshot {
                directory: source,
                profile: expected.clone(),
                tree,
            },
        ))
    }

    /// Replaces the original instance and retains its previous files as a visible backup.
    pub fn publish_upgrade_in_place(
        self,
        snapshot: InstanceUpgradeSnapshot,
        mut upgraded: Profile,
        version_id: &str,
        backup_name: String,
    ) -> io::Result<PathBuf> {
        let source = &snapshot.directory;
        let _lock = Document::Profile.lock(source).map_err(io::Error::from)?;
        let bytes = original_marker(source, &snapshot.profile)?;
        prepare_upgraded_profile(
            self.directory(),
            &snapshot.profile,
            &mut upgraded,
            version_id,
            &bytes,
        )?;
        let backup = backup_profile(&snapshot.profile, backup_name)?;
        let (holding, _holding_lock) = reserve_instance_move(source)?;
        move_instance_folder(source, &holding)?;
        let backup_path = source.with_file_name(backup.id());
        if let Err(error) = snapshot.prepare_backup(&holding, &backup, &bytes) {
            return restore_after_move_failure(source, &holding, error);
        }
        if let Err(error) = move_instance_folder(&holding, &backup_path) {
            return restore_backup(source, &holding, &bytes, error);
        }
        move_instance_folder(self.directory(), source)
            .or_else(|error| restore_backup(source, &backup_path, &bytes, error))?;
        Ok(backup_path)
    }

    /// Only a portable archive in the staged mods directory can be edited.
    pub fn upgrade_mod_path(&self, relative_path: &str) -> io::Result<PathBuf> {
        let mods = ManagedFile::InstanceMods.path(self.directory());
        let relative = Path::new(relative_path);
        let path = self.directory().join(relative);
        let name = path.file_name().and_then(|name| name.to_str());
        if relative.is_absolute()
            || path.parent() != Some(mods.as_path())
            || !name.is_some_and(is_portable_directory_name)
            || toggle_state(ResourceKind::Mod, relative_path).is_none()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid mod path.",
            ));
        }
        Ok(path)
    }

    /// Renames a staged mod to its disabled name, preserving both files on conflict.
    pub fn disable_upgrade_mod(&self, relative_path: &str) -> io::Result<()> {
        let state = toggle_state(ResourceKind::Mod, relative_path)
            .filter(|state| state.enabled)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "Expected an enabled mod.")
            })?;
        let path = self.upgrade_mod_path(relative_path)?;
        let disabled = self.upgrade_mod_path(&state.counterpart)?;
        // An existing disabled copy with the same name remains available in the source.
        // Refuse to overwrite it when preparing an upgraded copy.
        move_file(&path, &disabled)
    }

    /// Uses a same-filesystem temporary directory for verified replacement downloads.
    pub fn stage_upgrade_download(&self) -> io::Result<tempfile::TempDir> {
        tempfile::tempdir_in(self.directory())
    }

    /// Replaces only the staged copy, and never overwrites a different mod.
    pub fn replace_upgrade_mod(
        &self,
        previous: &str,
        new_name: &str,
        verified: &Path,
    ) -> io::Result<()> {
        let previous = self.upgrade_mod_path(previous)?;
        if !is_enabled_mod_filename(new_name) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid replacement file name.",
            ));
        }
        let destination = ManagedFile::InstanceMods
            .path(self.directory())
            .join(new_name);
        if previous == destination {
            fs::remove_file(&previous)?;
            return move_file(verified, &destination);
        }
        move_file(verified, &destination)?;
        fs::remove_file(previous)
    }
}

/// A replacement must be a portable filename for an enabled mod archive.
pub fn is_enabled_mod_filename(name: &str) -> bool {
    is_portable_directory_name(name)
        && toggle_state(ResourceKind::Mod, name).is_some_and(|state| state.enabled)
}

impl InstanceUpgradeSnapshot {
    fn prepare_backup(&self, holding: &Path, backup: &Profile, bytes: &[u8]) -> io::Result<()> {
        let captured = original_marker(holding, &self.profile)?;
        if captured != bytes {
            return Err(changed_source());
        }
        self.tree.check(holding, &exclusions(holding))?;
        save(holding, backup).map_err(io::Error::other)
    }
}

fn prepare_upgraded_profile(
    directory: &Path,
    original: &Profile,
    upgraded: &mut Profile,
    version_id: &str,
    marker: &[u8],
) -> io::Result<()> {
    upgraded.id.clone_from(&original.id);
    upgraded.playtime.clone_from(&original.playtime);
    upgraded
        .instance
        .created_at
        .clone_from(&original.instance.created_at);
    if !set_ready(upgraded, version_id) {
        return Err(io::Error::other("An upgrade must name a game."));
    }
    super::validate(upgraded).map_err(io::Error::other)?;
    // Seed the staged marker so save preserves fields written by a newer build.
    write_atomic(&Document::Profile.path(directory), marker)?;
    save(directory, upgraded).map_err(io::Error::other)
}

fn backup_profile(original: &Profile, name: String) -> io::Result<Profile> {
    let mut backup = original.clone();
    backup.id = uuid::Uuid::new_v4().to_string();
    backup.instance.name = name;
    super::validate(&backup).map_err(io::Error::other)?;
    Ok(backup)
}

fn restore_backup<T>(
    source: &Path,
    backup: &Path,
    bytes: &[u8],
    error: io::Error,
) -> io::Result<T> {
    if let Err(restore) = move_instance_folder(backup, source) {
        return Err(io::Error::other(format!(
            "Upgrade failed ({error}). The original files remain at {} ({restore}).",
            backup.display(),
        )));
    }
    if let Err(restore) = write_atomic(&Document::Profile.path(source), bytes) {
        return Err(io::Error::other(format!(
            "Upgrade failed ({error}). The original files are at {} but the profile marker could not be restored ({restore}).",
            source.display(),
        )));
    }
    Err(error)
}

fn exclusions(root: &Path) -> [PathBuf; 3] {
    [
        Document::Profile.path(root),
        ManagedFile::InstanceContentCache.path(root),
        ManagedFile::InstanceContentStaging.path(root),
    ]
}

fn original_marker(source: &Path, expected: &Profile) -> io::Result<Vec<u8>> {
    let metadata = source.symlink_metadata()?;
    if !metadata.is_dir() || super::is_link(&metadata) {
        return Err(changed_source());
    }
    read_marker(&Document::Profile.path(source))
        .map_err(io::Error::other)?
        .filter(|(_, current)| current == expected)
        .map(|(bytes, _)| bytes)
        .ok_or_else(changed_source)
}

fn check_source(source: &Path, expected: &Profile) -> io::Result<()> {
    if read(source).map_err(io::Error::other)?.as_ref() == Some(expected) {
        Ok(())
    } else {
        Err(changed_source())
    }
}

fn changed_source() -> io::Error {
    io::Error::other("The source profile changed. Preview the upgrade again.")
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/state/src/profile/upgrade.rs"]
mod tests;
