// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io;
use std::path::{Path, PathBuf};

use axlauncher_content_index::{Cache, Target};
use axlauncher_instance_content::targets::{self, GameTarget};
use axlauncher_minecraft_instances::ContentLocation;
use axlauncher_state::profile::{self, ContentFileError, ContentFiles, DiscoveredProfile, Profile};
use axlauncher_storage::{DataDir, DataPath, Document, ManagedFile, is_real_directory};

use super::ContentError;

/// A discovered instance identity and its physical game directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentInstance {
    directory: PathBuf,
    owner: Owner,
    modpack: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Owner {
    Profile(String),
    Minecraft {
        root: uuid::Uuid,
        content: Box<ContentLocation>,
        target: Option<Target>,
    },
}

impl ContentInstance {
    pub fn new(entry: &DiscoveredProfile) -> Self {
        Self::profile_entry(
            entry.directory.clone(),
            entry.profile.id().to_owned(),
            entry.profile.source.is_some(),
        )
    }

    pub(in crate::desktop::events::content) fn profile_entry(
        directory: PathBuf,
        id: String,
        modpack: bool,
    ) -> Self {
        Self {
            directory,
            owner: Owner::Profile(id),
            modpack,
        }
    }

    pub(in crate::desktop) fn minecraft(
        directory: PathBuf,
        root: uuid::Uuid,
        content: ContentLocation,
        game: Option<GameTarget>,
        modpack: bool,
    ) -> Self {
        Self {
            directory,
            owner: Owner::Minecraft {
                root,
                content: Box::new(content),
                target: game.as_ref().and_then(targets::target),
            },
            modpack,
        }
    }

    /// Stable identity for pending content in this launcher session.
    pub fn key(&self) -> Option<crate::desktop::instance_identity::InstanceKey> {
        use crate::desktop::instance_identity::InstanceKey;
        match &self.owner {
            Owner::Profile(id) => uuid::Uuid::try_parse(id).ok().map(InstanceKey::Profile),
            Owner::Minecraft { root, .. } => Some(InstanceKey::Minecraft {
                root: *root,
                folder: self.directory.file_name()?.to_str()?.to_owned(),
            }),
        }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn is_modpack(&self) -> bool {
        self.modpack
    }

    pub(super) fn game_directory(&self) -> &Path {
        match &self.owner {
            Owner::Profile(_) => &self.directory,
            Owner::Minecraft { content, .. } => content.directory(),
        }
    }

    pub(super) fn read_cache(&self) -> std::io::Result<Cache> {
        Cache::read(&self.cache_path())
    }

    pub(super) fn cache_path(&self) -> PathBuf {
        match &self.owner {
            Owner::Profile(_) => ManagedFile::InstanceContentCache.path(&self.directory),
            Owner::Minecraft { content, .. } => content.cache(),
        }
    }

    pub(super) fn belongs_to(&self, data: &DataDir) -> bool {
        match &self.owner {
            Owner::Profile(_) => self.directory.parent() == Some(data.path(DataPath::Profiles)),
            Owner::Minecraft { root, content, .. } => registered(data, *root, content.root()),
        }
    }

    pub(super) fn target(&self) -> Result<Option<Target>, ContentError> {
        match &self.owner {
            Owner::Profile(id) => Ok(profile_target(&self.profile(id)?)),
            Owner::Minecraft {
                content, target, ..
            } => {
                content
                    .validate()
                    .map_err(|_| ContentError::InstanceChanged)?;
                Ok(target.clone())
            }
        }
    }

    pub(super) fn workspace_profile(&self) -> Result<Profile, ContentError> {
        let Owner::Profile(id) = &self.owner else {
            return Err(ContentError::InstanceChanged);
        };
        self.profile(id)
    }

    pub(super) fn location(
        &self,
        data: &DataDir,
        relative: Option<&str>,
    ) -> Result<PathBuf, ContentFileError> {
        self.check_scope(data)?;
        match &self.owner {
            Owner::Profile(id) => profile::content_location(data, &self.directory, id, relative),
            Owner::Minecraft { content, .. } => {
                content
                    .validate()
                    .map_err(|_| ContentFileError::InstanceChanged)?;
                profile::content_file_location(content.directory(), relative)
            }
        }
    }

    pub(super) fn files(&self, data: &DataDir) -> Result<ContentFiles, ContentFileError> {
        self.check_scope(data)?;
        match &self.owner {
            Owner::Profile(id) => profile::lock_content_files(data, &self.directory, id),
            Owner::Minecraft { content, .. } => {
                let writer = content.lock_edit().map_err(content_lock_error)?;
                Ok(ContentFiles::new(
                    content.directory().to_owned(),
                    content.staging(),
                    writer,
                ))
            }
        }
    }

    pub(super) fn write_cache(
        &self,
        write: impl FnOnce(&Path) -> std::io::Result<()>,
    ) -> Result<(), ContentError> {
        match &self.owner {
            Owner::Profile(id) => {
                let _writer =
                    Document::try_lock_profile(&self.directory).map_err(cache_lock_error)?;
                self.profile(id)?;
                write(&self.cache_path())?;
            }
            Owner::Minecraft { content, .. } => {
                let _writer = content.lock()?;
                write(&self.cache_path())?;
            }
        }
        Ok(())
    }

    fn check_scope(&self, data: &DataDir) -> Result<(), ContentFileError> {
        self.belongs_to(data)
            .then_some(())
            .ok_or(ContentFileError::InstanceChanged)
    }

    fn profile(&self, id: &str) -> Result<Profile, ContentError> {
        if !self
            .directory
            .symlink_metadata()
            .is_ok_and(|metadata| is_real_directory(&metadata))
        {
            return Err(ContentError::InstanceChanged);
        }
        profile::read(&self.directory)?
            .filter(|profile| profile.id() == id)
            .ok_or(ContentError::InstanceChanged)
    }
}

fn registered(data: &DataDir, id: uuid::Uuid, root: &Path) -> bool {
    axlauncher_state::load_settings(data.path(DataPath::Root)).is_ok_and(|saved| {
        saved
            .data
            .minecraft_roots()
            .any(|entry| entry.id() == id && entry.path() == root)
    })
}

fn content_lock_error(error: io::Error) -> ContentFileError {
    match error.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::ResourceBusy => ContentFileError::InUse,
        io::ErrorKind::InvalidInput | io::ErrorKind::NotADirectory | io::ErrorKind::NotFound => {
            ContentFileError::InstanceChanged
        }
        _ => error.into(),
    }
}

fn cache_lock_error(error: axlauncher_storage::LockError) -> ContentError {
    let error = io::Error::from(error);
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => ContentError::InstanceChanged,
        _ => error.into(),
    }
}

fn profile_target(profile: &Profile) -> Option<Target> {
    let game = profile.game()?;
    targets::target(&GameTarget {
        minecraft: game.minecraft.clone(),
        loader: game.loader.as_ref().map(|loader| loader.kind.clone()),
    })
}

#[cfg(test)]
#[path = "../../../../../../tests/apps/core/src/desktop/events/content/instance.rs"]
mod tests;
