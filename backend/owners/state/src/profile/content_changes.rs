// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeSet, ffi::OsString, fs, io, path::Path};

use axlauncher_storage::{ManagedFile, move_file};

use super::{
    ContentDestination, ContentFileError, ContentFileStamp, ContentFiles, Resource,
    resource_directory::{ResourceDirectory, file_error, require_directory},
    resources::scan_content_folder,
};

use super::content_journal::{Change, Journal, Source, file_stamp, world_stamp};

/// The observed names and file stamps of one resource directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentBasis {
    destination: ContentDestination,
    world_stamp: Option<ContentFileStamp>,
    entries: Vec<(OsString, ContentFileStamp)>,
    directory_exists: bool,
}

/// One verified file in the instance's staging directory and its final filename.
pub struct ContentAddition<'a> {
    pub staged: &'a Path,
    pub file_name: &'a str,
}

/// The additions and enables to publish together under the content writer lock.
#[derive(Clone, Copy)]
pub struct ContentChangeSet<'a> {
    pub destination: &'a ContentDestination,
    pub basis: &'a ContentBasis,
    pub additions: &'a [ContentAddition<'a>],
    pub enables: &'a [String],
}

#[derive(Debug, thiserror::Error)]
pub enum ContentChangeError {
    #[error("the content directory changed after planning")]
    Stale,
    #[error("the content destination already exists")]
    TargetExists,
    #[error("invalid content change path")]
    InvalidPath,
    #[error("content rollback is incomplete: {0}")]
    RollbackIncomplete(#[source] io::Error),
    #[error(transparent)]
    File(ContentFileError),
}

impl From<ContentFileError> for ContentChangeError {
    fn from(error: ContentFileError) -> Self {
        match error {
            ContentFileError::InvalidPath => Self::InvalidPath,
            ContentFileError::TargetExists => Self::TargetExists,
            error => Self::File(error),
        }
    }
}

impl From<io::Error> for ContentChangeError {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::InvalidInput {
            Self::InvalidPath
        } else {
            file_error(error).into()
        }
    }
}

/// A sorted snapshot of the directory before preparing a content change.
pub fn content_basis(
    game_dir: &Path,
    destination: &ContentDestination,
) -> Result<ContentBasis, ContentChangeError> {
    require_directory(game_dir)?;
    let folder = ResourceDirectory::new(game_dir, destination)?;
    snapshot(game_dir, &folder)
}

/// The archives under one install destination, scoped to the selected world for data packs.
pub fn scan_destination(
    root: &Path,
    destination: &ContentDestination,
) -> Result<Vec<Resource>, ContentFileError> {
    let folder = ResourceDirectory::new(root, destination)?;
    folder.exists()?;
    Ok(scan_content_folder(
        folder.path(),
        &destination.relative_directory(),
        destination.kind(),
    )?)
}

fn snapshot(
    game_dir: &Path,
    folder: &ResourceDirectory,
) -> Result<ContentBasis, ContentChangeError> {
    let world_stamp = match world_stamp(game_dir, folder.destination()) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(ContentChangeError::Stale);
        }
        result => result?,
    };
    let directory_exists = folder.exists()?;
    let mut entries = Vec::new();
    if directory_exists {
        for entry in fs::read_dir(folder.path())? {
            let entry = entry?;
            let metadata = entry.metadata()?;
            entries.push((
                entry.file_name(),
                ContentFileStamp {
                    size: metadata.len(),
                    modified: metadata.modified()?,
                },
            ));
        }
    }
    entries.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
    Ok(ContentBasis {
        destination: folder.destination().clone(),
        world_stamp,
        entries,
        directory_exists,
    })
}

impl ContentFiles {
    /// Publishes all staged files and enables, rolling back if any move fails.
    pub fn apply(&self, set: ContentChangeSet<'_>) -> Result<(), ContentChangeError> {
        self.apply_with(set, move_file)
    }

    fn apply_with(
        &self,
        set: ContentChangeSet<'_>,
        move_one: impl Fn(&Path, &Path) -> io::Result<()>,
    ) -> Result<(), ContentChangeError> {
        self.recover_interrupted()
            .map_err(ContentChangeError::RollbackIncomplete)?;
        let folder = match ResourceDirectory::new(self.directory(), set.destination) {
            Err(ContentFileError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                return Err(ContentChangeError::Stale);
            }
            result => result?,
        };
        let basis = snapshot(self.directory(), &folder)?;
        if &basis != set.basis {
            return Err(ContentChangeError::Stale);
        }
        let changes = self.changes(&folder, &basis, &set)?;
        if changes.is_empty() {
            return Ok(());
        }
        self.ensure_staging()?;
        let path = ManagedFile::ContentChangeJournal.path(self.staging_root());
        let journal = Journal::new(
            set.destination.clone(),
            basis.world_stamp,
            !basis.directory_exists,
            changes,
        );
        journal.write(&path)?;
        let result = journal.apply(&folder, self.staging_root(), &path, move_one);
        if let Err(error) = result {
            journal
                .rollback(&folder, self.staging_root(), &path)
                .map_err(ContentChangeError::RollbackIncomplete)?;
            return Err(error.into());
        }
        Ok(())
    }

    fn changes(
        &self,
        folder: &ResourceDirectory,
        basis: &ContentBasis,
        set: &ContentChangeSet<'_>,
    ) -> Result<Vec<Change>, ContentChangeError> {
        let mut occupied: BTreeSet<_> = basis
            .entries
            .iter()
            .map(|(name, _)| name.to_string_lossy().to_lowercase())
            .collect();
        let mut sources = BTreeSet::new();
        let mut changes = Vec::with_capacity(set.additions.len() + set.enables.len());
        for addition in set.additions {
            let path = self.staged_path(addition.staged)?;
            let source = Source::staged(self.staging_root(), &path)?;
            let stamp = file_stamp(&path)?.ok_or(ContentChangeError::InvalidPath)?;
            reserve_change(
                folder,
                &mut occupied,
                &mut sources,
                &mut changes,
                Change::new(source, addition.file_name.to_owned(), stamp),
            )?;
        }
        for enable in set.enables {
            let change = enable_change(folder, enable)?;
            reserve_change(folder, &mut occupied, &mut sources, &mut changes, change)?;
        }
        Ok(changes)
    }
}

fn enable_change(folder: &ResourceDirectory, relative: &str) -> Result<Change, ContentChangeError> {
    let (name, state) = folder.content_file(relative)?;
    if state.enabled {
        return Err(ContentChangeError::InvalidPath);
    }
    let (target, _) = folder.content_file(&state.counterpart)?;
    let stamp = file_stamp(&folder.file_path(name))?.ok_or(ContentChangeError::Stale)?;
    Ok(Change::new(
        Source::disabled(name)?,
        target.to_owned(),
        stamp,
    ))
}

fn reserve_change(
    folder: &ResourceDirectory,
    occupied: &mut BTreeSet<String>,
    sources: &mut BTreeSet<Source>,
    changes: &mut Vec<Change>,
    change: Change,
) -> Result<(), ContentChangeError> {
    if !folder.is_enabled_filename(change.destination()) {
        return Err(ContentChangeError::InvalidPath);
    }
    if !occupied.insert(change.destination().to_lowercase())
        || !sources.insert(change.source().clone())
    {
        return Err(ContentChangeError::TargetExists);
    }
    changes.push(change);
    Ok(())
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/state/src/profile/content_changes.rs"]
mod tests;
