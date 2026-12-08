// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};
use std::{fs, io};

use axlauncher_domain::pack::{PackLink, PackLock};
use axlauncher_storage::{
    GameDir, GameLayout, ManagedFile, MinecraftStaging, VersionPath, is_real_directory,
    move_instance_folder, write_atomic,
};

/// A version directory prepared on the registered root's filesystem.
pub struct StagedInstance {
    pub(super) game: GameDir,
    staging: MinecraftStaging,
    pub(super) name: String,
    upgrade: bool,
}

impl StagedInstance {
    /// Reserves a private stage independently of the shared game files.
    pub fn new(game: GameDir, name: &str) -> io::Result<Self> {
        Self::create(game, name, false)
    }

    /// Reserves a private stage for an existing linked native version.
    pub fn for_upgrade(game: GameDir, name: &str) -> io::Result<Self> {
        Self::create(game, name, true)
    }

    fn create(game: GameDir, name: &str, upgrade: bool) -> io::Result<Self> {
        if !axlauncher_domain::is_version_id(name) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Enter a valid instance folder name.",
            ));
        }
        check_writable_tree(&game)?;
        check_destination(&game, name, upgrade)?;
        let staging = MinecraftStaging::new(game.root(), name)?;
        Ok(Self {
            game,
            staging,
            name: name.to_owned(),
            upgrade,
        })
    }

    pub fn staging(&self) -> &Path {
        self.staging.path()
    }

    pub fn check_destination(&self) -> io::Result<()> {
        check_writable_tree(&self.game)?;
        check_destination(&self.game, &self.name, self.upgrade)
    }

    pub(super) fn is_upgrade(&self) -> bool {
        self.upgrade
    }

    pub fn directory(&self) -> PathBuf {
        ManagedFile::MinecraftStagedFolder(&self.name).path(self.staging())
    }

    /// The completed instance becomes discoverable with one no-replace move.
    pub fn publish(self, base: &str) -> io::Result<PathBuf> {
        if self.upgrade {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.check_destination()?;
        let destination = self.game.versions().join(&self.name);
        self.write_document(base)?;
        fs::create_dir_all(self.game.versions())?;
        move_instance_folder(&self.directory(), &destination)?;
        Ok(destination)
    }

    /// Records the link and lock inside the private, isolated version stage.
    pub fn set_pack(
        &mut self,
        link: &PackLink,
        lock: &PackLock,
    ) -> Result<(), crate::SidecarError> {
        crate::sidecar::set_staged_pack(&self.directory(), link, lock)
    }

    pub fn accepts_pack_path(&self, relative: &str) -> bool {
        accepts_pack_path(&self.game, &self.name, relative)
    }

    pub(super) fn write_document(&self, base: &str) -> io::Result<()> {
        let files = self.staging();
        let jar = ManagedFile::MinecraftStagedClient(&self.name).path(files);
        if !jar.symlink_metadata()?.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The staged client is not a regular JAR file.",
            ));
        }
        let vanilla = fs::read(ManagedFile::MinecraftVanillaInput.path(files))?;
        let loader = optional_read(&ManagedFile::MinecraftLoaderInput.path(files))?;
        let document = crate::version_document::version_document(
            &vanilla,
            loader.as_deref(),
            &self.name,
            base,
        )
        .map_err(io::Error::other)?;
        write_atomic(
            &ManagedFile::MinecraftStagedVersion(&self.name).path(files),
            &document,
        )
    }
}

pub(super) fn accepts_pack_path(game: &GameDir, name: &str, relative: &str) -> bool {
    let Some(first) = relative.split('/').next() else {
        return false;
    };
    let first = first.to_lowercase();
    let reserved = [
        VersionPath::Document,
        VersionPath::ClientJar,
        VersionPath::LocalNatives,
    ];
    let mut reserved = reserved
        .map(|kind| game.version_path(name, kind))
        .into_iter()
        .chain([ManagedFile::MinecraftPrivate.path(game.versions())]);
    reserved.all(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.to_lowercase() != first)
    })
}

fn check_destination(game: &GameDir, name: &str, upgrade: bool) -> io::Result<()> {
    if upgrade {
        let directory = crate::version_directory(game, name)?;
        let settings = crate::sidecar::read(&directory)?;
        if !settings.isolated() || settings.pack().is_none() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(())
    } else {
        require_vacant(&game.versions().join(name))
    }
}

pub fn check_writable_tree(game: &GameDir) -> io::Result<()> {
    if !matches!(game.layout(), GameLayout::Minecraft { .. })
        || !is_real_directory(&game.root().symlink_metadata()?)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "A real Minecraft root directory is required.",
        ));
    }
    let staging = ManagedFile::MinecraftStaging.path(game.root());
    for path in [
        &ManagedFile::MinecraftPrivate.path(game.root()),
        staging.as_path(),
        &ManagedFile::MinecraftLocks.path(game.root()),
        game.versions(),
        game.assets(),
        game.libraries(),
    ] {
        match path.symlink_metadata() {
            Ok(metadata) if is_real_directory(&metadata) => (),
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("{} is not a regular directory.", path.display()),
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn optional_read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        result => result.map(Some),
    }
}

fn require_vacant(path: &Path) -> io::Result<()> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} already exists.", path.display()),
        )),
    }
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/minecraft_instances/src/publication.rs"]
mod tests;
