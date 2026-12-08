// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use axlauncher_domain::pack::{PackLink, PackLock};
use axlauncher_launch::version;
use axlauncher_storage::{
    GameDir, InstanceFolderSnapshot, ManagedFile, VersionPath, copy_instance_folder,
    move_instance_folder,
};

use crate::{
    FolderEdits, Game, Settings, StagedInstance, identification,
    mutations::{reject_dependents, rename},
    publication::accepts_pack_path,
    sidecar,
};

/// A linked version's checked document and pack metadata at review time.
#[derive(PartialEq, Eq)]
pub struct NativePackSource {
    directory: PathBuf,
    document: Vec<u8>,
    game: Game,
    settings: Settings,
    lock: PackLock,
}

impl NativePackSource {
    pub fn link(&self) -> Option<&PackLink> {
        self.settings.pack()
    }
    pub fn game(&self) -> &Game {
        &self.game
    }
    pub fn lock(&self) -> &PackLock {
        &self.lock
    }

    pub(super) fn read(tree: &GameDir, folder: &str, directory: PathBuf) -> io::Result<Self> {
        let settings = sidecar::read(&directory)?;
        if !settings.isolated() || settings.pack().is_none() {
            return Err(source_changed());
        }
        let lock = sidecar::read_pack_lock(&directory)?.ok_or_else(source_changed)?;
        let version = version::load(tree, folder).map_err(io::Error::other)?;
        let (game, issue) = identification::identify(tree, folder, version);
        if let Some(issue) = issue {
            return Err(io::Error::other(issue));
        }
        let path = version::document_path(tree, folder).map_err(io::Error::other)?;
        let document = fs::read(path)?;
        Ok(Self {
            directory,
            document,
            game,
            settings,
            lock,
        })
    }
}

/// The staged copy and locks used for a native version swap.
pub struct NativePackUpgrade<'a> {
    stage: &'a StagedInstance,
    expected: &'a NativePackSource,
    tree: InstanceFolderSnapshot,
    _edits: FolderEdits<'a>,
}

impl<'a> NativePackUpgrade<'a> {
    /// Copies the current version under its install, version and content locks.
    pub fn prepare(
        stage: &'a StagedInstance,
        expected: &'a NativePackSource,
    ) -> io::Result<NativePackUpgrade<'a>> {
        if !stage.is_upgrade() || stage.game.versions().join(&stage.name) != expected.directory {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let edits = FolderEdits::new(&stage.game, &stage.name)?;
        verify_source(&stage.game, &stage.name, expected)?;
        reject_dependents(&stage.game, &stage.name)?;
        let tree = copy_instance_folder(
            &expected.directory,
            &stage.directory(),
            &exclusions(&stage.game, &stage.name, &expected.directory),
        )?;
        Ok(NativePackUpgrade {
            stage,
            expected,
            tree,
            _edits: edits,
        })
    }
}

impl NativePackUpgrade<'_> {
    /// Preserves the prior version as a launchable sibling with its own version ID.
    pub fn publish(
        self,
        game: &str,
        link: &PackLink,
        lock: &PackLock,
        begin_commit: impl FnOnce() -> bool,
    ) -> io::Result<Option<PathBuf>> {
        let stage = self.stage;
        let source = &self.expected.directory;
        let backup_name = backup_name(&stage.game, &stage.name)?;
        if self.expected.link().is_none_or(|current| {
            current.project != link.project || current.version == link.version
        }) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "The update must name another release of the linked project.",
            ));
        }
        sidecar::upgrade_staged_pack(&stage.directory(), link, lock)?;
        stage.write_document(game)?;
        verify_source(&stage.game, &stage.name, self.expected)?;
        self.tree
            .check(source, &exclusions(&stage.game, &stage.name, source))?;
        if !begin_commit() {
            return Ok(None);
        }
        let backup = rename::rename(&stage.game, &stage.name, source, &backup_name)?;
        let result = self
            .tree
            .check(&backup, &exclusions(&stage.game, &backup_name, &backup))
            .and_then(|()| move_instance_folder(&stage.directory(), source));
        if let Err(error) = result {
            return Err(restore(
                &stage.game,
                &backup_name,
                &backup,
                &stage.name,
                error,
            ));
        }
        Ok(Some(backup))
    }
}

fn restore(
    game: &GameDir,
    backup_name: &str,
    backup: &Path,
    source_name: &str,
    error: io::Error,
) -> io::Error {
    match rename::rename(game, backup_name, backup, source_name) {
        Ok(_) => error,
        Err(rollback) => io::Error::other(format!(
            "Could not install the update ({error}) or restore its original name ({rollback}). The previous version remains at {}.",
            backup.display()
        )),
    }
}

fn exclusions(game: &GameDir, folder: &str, directory: &Path) -> Vec<PathBuf> {
    [
        VersionPath::Document,
        VersionPath::ClientJar,
        VersionPath::LocalNatives,
    ]
    .into_iter()
    .map(|path| game.version_path(folder, path))
    .chain(
        [
            ManagedFile::MinecraftContentCache,
            ManagedFile::MinecraftContentStaging,
            ManagedFile::MinecraftProcessorIncomplete,
        ]
        .map(|file| file.path(directory)),
    )
    .collect()
}

fn verify_source(game: &GameDir, name: &str, expected: &NativePackSource) -> io::Result<()> {
    let current = NativePackSource::read(game, name, expected.directory.clone())?;
    if current != *expected {
        return Err(source_changed());
    }
    if expected
        .lock
        .files
        .keys()
        .any(|path| !accepts_pack_path(game, name, path.as_str()))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The pack lock covers a reserved Minecraft version path.",
        ));
    }
    Ok(())
}

fn backup_name(game: &GameDir, name: &str) -> io::Result<String> {
    const MAX_PREFIX_CHARS: usize = 48;
    let prefix: String = name.chars().take(MAX_PREFIX_CHARS).collect();
    for index in 1..=u16::MAX {
        let name = if index == 1 {
            format!("{prefix} (backup)")
        } else {
            format!("{prefix} (backup {index})")
        };
        match game.versions().join(&name).symlink_metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(name),
            Err(error) => return Err(error),
            Ok(_) => (),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

fn source_changed() -> io::Error {
    io::Error::new(
        io::ErrorKind::WouldBlock,
        "The linked Minecraft version changed. Review the update again.",
    )
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/minecraft_instances/src/upgrade.rs"]
mod tests;
