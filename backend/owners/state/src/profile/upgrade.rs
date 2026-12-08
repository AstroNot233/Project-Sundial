// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Copies and edits private instance staging before an upgrade is published.

use std::{
    io,
    path::{Path, PathBuf},
};

use axlauncher_storage::{
    DataDir, DirectoryDocument, InstanceFolderSnapshot, ManagedFile, copy_instance_folder,
    move_instance_folder, reserve_instance_move, write_atomic,
};

use super::{
    ContentDestination, ContentFileError, Game, Profile, StagedProfile,
    content_files::promote,
    folders::{current_directory, restore_after_move_failure},
    read, read_marker,
    resource_directory::ResourceDirectory,
    save,
};

/// The source data read into private staging.
pub struct InstanceUpgradeSnapshot {
    directory: PathBuf,
    profile: Profile,
    tree: InstanceFolderSnapshot,
}

impl StagedProfile {
    /// Records the new pack lock before the upgraded profile becomes visible.
    pub fn stage_upgrade_pack_lock(
        &self,
        profile: &Profile,
        lock: &axlauncher_domain::pack::PackLock,
    ) -> io::Result<()> {
        super::pack::write_staged_lock(self.directory(), profile, Some(lock))
            .map_err(io::Error::other)
    }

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
        let _lock = DirectoryDocument::Profile
            .lock(&source)
            .map_err(io::Error::from)?;
        check_source(&source, expected)?;
        let tree = copy_instance_folder(&source, self.directory(), &exclusions(&source))?;
        let marker = original_marker(&source, expected)?;
        seed_profile_marker(self.directory(), &marker)?;
        let mut copy = Profile::new(name, Some(game));
        copy.copy_preferences_from(expected);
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
        let _lock = DirectoryDocument::Profile
            .lock(source)
            .map_err(io::Error::from)?;
        let bytes = original_marker(source, &snapshot.profile)?;
        prepare_upgraded_profile(
            self.directory(),
            &snapshot.profile,
            &mut upgraded,
            version_id,
            &bytes,
        )?;
        let backup = snapshot.profile.backup_profile(backup_name)?;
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
    pub fn upgrade_mod_path(&self, relative_path: &str) -> Result<PathBuf, ContentFileError> {
        let mods = ResourceDirectory::existing(self.directory(), ContentDestination::Mods)?;
        let (name, _) = mods.content_file(relative_path)?;
        Ok(mods.file_path(name))
    }

    /// Renames a staged mod to its disabled name, preserving both files on conflict.
    pub fn disable_upgrade_mod(&self, relative_path: &str) -> Result<(), ContentFileError> {
        let mods = ResourceDirectory::existing(self.directory(), ContentDestination::Mods)?;
        let (name, state) = mods.content_file(relative_path)?;
        if !state.enabled {
            return Err(ContentFileError::InvalidPath);
        }
        mods.toggle(name, state)
    }

    /// Replaces only the staged copy, and never overwrites a different mod.
    pub fn replace_upgrade_mod(
        &self,
        previous: &str,
        new_name: &str,
        verified: &Path,
    ) -> Result<(), ContentFileError> {
        let mods = ResourceDirectory::existing(self.directory(), ContentDestination::Mods)?;
        let (old, state) = mods.content_file(previous)?;
        let new_path = mods.replacement_path(new_name, state.enabled)?;
        let (new, _) = mods.content_file(&new_path)?;
        mods.check_collision(old, new)?;
        let download_directory = verified.parent().ok_or(ContentFileError::InvalidPath)?;
        let backup = ManagedFile::ReplacedContent { file_name: old }.path(download_directory);
        promote(
            &mods.file_path(old),
            verified,
            &mods.file_path(new),
            &backup,
        )
    }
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
    upgraded.preserve_identity(original);
    if !upgraded.set_ready(version_id) {
        return Err(io::Error::other("An upgrade must name a game."));
    }
    upgraded.validate().map_err(io::Error::other)?;
    seed_profile_marker(directory, marker)?;
    save(directory, upgraded).map_err(io::Error::other)
}

fn seed_profile_marker(directory: &Path, marker: &[u8]) -> io::Result<()> {
    // The normal profile save merges fields written by a newer build.
    write_atomic(&DirectoryDocument::Profile.path(directory), marker)
}

impl Profile {
    fn copy_preferences_from(&mut self, original: &Self) {
        self.instance.icon.clone_from(&original.instance.icon);
        self.memory = original.memory;
    }

    fn preserve_identity(&mut self, original: &Self) {
        self.id.clone_from(&original.id);
        self.instance.name.clone_from(&original.instance.name);
        self.playtime.clone_from(&original.playtime);
        self.instance
            .created_at
            .clone_from(&original.instance.created_at);
    }

    fn backup_profile(&self, name: String) -> io::Result<Self> {
        let mut backup = self.clone();
        backup.id = uuid::Uuid::new_v4().to_string();
        backup.instance.name = name;
        backup.validate().map_err(io::Error::other)?;
        Ok(backup)
    }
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
    if let Err(restore) = write_atomic(&DirectoryDocument::Profile.path(source), bytes) {
        return Err(io::Error::other(format!(
            "Upgrade failed ({error}). The original files are at {} but the profile marker could not be restored ({restore}).",
            source.display(),
        )));
    }
    Err(error)
}

fn exclusions(root: &Path) -> [PathBuf; 4] {
    [
        DirectoryDocument::Profile.path(root),
        ManagedFile::InstancePackLock.path(root),
        ManagedFile::InstanceContentCache.path(root),
        ManagedFile::InstanceContentStaging.path(root),
    ]
}

fn original_marker(source: &Path, expected: &Profile) -> io::Result<Vec<u8>> {
    let metadata = source.symlink_metadata()?;
    if !metadata.is_dir() || super::is_link(&metadata) {
        return Err(changed_source());
    }
    read_marker(&DirectoryDocument::Profile.path(source))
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
    io::Error::new(
        io::ErrorKind::WouldBlock,
        "The source profile changed. Preview the upgrade again.",
    )
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/state/src/profile/upgrade.rs"]
mod tests;
