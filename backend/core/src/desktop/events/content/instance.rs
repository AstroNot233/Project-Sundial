// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io;
use std::path::{Path, PathBuf};

use axlauncher_content_index::{Cache, Target};
use axlauncher_domain::pack::PackLock;
use axlauncher_instance_content::targets::{self, GameTarget};
use axlauncher_minecraft_instances::ContentLocation;
use axlauncher_state::profile::{
    self, ContentFileError, ContentFiles, DiscoveredProfile, Profile, ResourceKind,
};
use axlauncher_storage::{DataDir, DataPath, DirectoryDocument, ManagedFile, is_real_directory};

use crate::desktop::content_catalog::SearchTarget;

use super::ContentError;

/// A discovered instance identity and its physical game directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentInstance {
    directory: PathBuf,
    owner: Owner,
    linked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Owner {
    Profile(String),
    Minecraft {
        root: uuid::Uuid,
        content: Box<ContentLocation>,
        game: Option<GameTarget>,
        optifine: bool,
    },
}

impl ContentInstance {
    pub(in crate::desktop) fn native_pack_source(
        &self,
        data: &DataDir,
    ) -> Result<
        Option<(
            axlauncher_state::MinecraftRoot,
            axlauncher_minecraft_instances::NativePackSource,
        )>,
        ContentError,
    > {
        let Owner::Minecraft { root, content, .. } = &self.owner else {
            return Ok(None);
        };
        let locations =
            axlauncher_state::locations::load_locations(data).map_err(io::Error::other)?;
        let registered = locations
            .minecraft_roots()
            .find(|entry| entry.id() == *root && entry.path() == content.root())
            .cloned()
            .ok_or(ContentError::InstanceChanged)?;
        Ok(Some((registered, content.pack_source()?)))
    }

    pub(in crate::desktop) fn accepts_pack_path(&self, path: &str) -> bool {
        match &self.owner {
            Owner::Profile(_) => true,
            Owner::Minecraft { content, .. } => content.accepts_pack_path(path),
        }
    }

    pub fn new(entry: &DiscoveredProfile) -> Self {
        Self::profile_entry(
            entry.directory.clone(),
            entry.profile.id().to_owned(),
            entry.profile.is_linked(),
        )
    }

    pub(in crate::desktop::events::content) fn profile_entry(
        directory: PathBuf,
        id: String,
        linked: bool,
    ) -> Self {
        Self {
            directory,
            owner: Owner::Profile(id),
            linked,
        }
    }

    pub(in crate::desktop) fn minecraft(
        directory: PathBuf,
        root: uuid::Uuid,
        content: ContentLocation,
        game: Option<GameTarget>,
        optifine: bool,
        linked: bool,
    ) -> Self {
        Self {
            directory,
            owner: Owner::Minecraft {
                root,
                content: Box::new(content),
                game,
                optifine,
            },
            linked,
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
        self.linked
    }

    pub(super) fn read_pack_lock(&self) -> Result<Option<PackLock>, ContentError> {
        match &self.owner {
            Owner::Profile(id) => {
                self.profile(id)?;
                Ok(profile::read_pack_lock(&self.directory)?)
            }
            Owner::Minecraft { content, .. } => Ok(content.read_pack_lock()?),
        }
    }

    pub(super) fn game_directory(&self) -> &Path {
        match &self.owner {
            Owner::Profile(_) => &self.directory,
            Owner::Minecraft { content, .. } => content.directory(),
        }
    }

    pub(in crate::desktop) fn read_cache(&self) -> std::io::Result<Cache> {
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
        Ok(self.game_target()?.as_ref().and_then(targets::target))
    }

    pub(super) fn target_for(&self, kind: ResourceKind) -> Result<Option<Target>, ContentError> {
        let Some(game) = self.game_target()? else {
            return Ok(None);
        };
        let shaders = if kind == ResourceKind::ShaderPack {
            self.shader_loaders(&game)?
        } else {
            Vec::new()
        };
        Ok(targets::for_kind(&game, kind, &shaders))
    }

    pub(super) fn browse_targets(&self) -> Result<Vec<(ResourceKind, SearchTarget)>, ContentError> {
        let Some(game) = self.game_target()? else {
            return Ok(Vec::new());
        };
        let shaders = self.shader_loaders(&game)?;
        let destinations = [
            ResourceKind::Mod,
            ResourceKind::ResourcePack,
            ResourceKind::ShaderPack,
            ResourceKind::DataPack,
        ];
        Ok(destinations
            .into_iter()
            .filter_map(|kind| {
                let target = targets::for_kind(&game, kind, &shaders)?;
                Some((kind, SearchTarget::from_instance(target)))
            })
            .collect())
    }

    pub(super) fn data_pack_worlds(&self) -> Result<Vec<String>, ContentError> {
        self.game_target()?;
        Ok(profile::data_pack_worlds(self.game_directory())?)
    }

    fn game_target(&self) -> Result<Option<GameTarget>, ContentError> {
        match &self.owner {
            Owner::Profile(id) => Ok(profile_target(&self.profile(id)?)),
            Owner::Minecraft { content, game, .. } => {
                content
                    .validate()
                    .map_err(|_| ContentError::InstanceChanged)?;
                Ok(game.clone())
            }
        }
    }

    fn shader_loaders(&self, game: &GameTarget) -> Result<Vec<&'static str>, ContentError> {
        let mods = profile::scan_kind(self.game_directory(), ResourceKind::Mod)?;
        let optifine = matches!(self.owner, Owner::Minecraft { optifine: true, .. });
        Ok([targets::IRIS, targets::OPTIFINE]
            .into_iter()
            .filter(|loader| {
                (*loader == targets::OPTIFINE && optifine)
                    || game
                        .loader
                        .as_deref()
                        .is_some_and(|name| name.eq_ignore_ascii_case(loader))
                    || mods.iter().any(|file| enabled_shader_mod(file, loader))
            })
            .collect())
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
                let _writer = DirectoryDocument::try_lock_profile(&self.directory)
                    .map_err(cache_lock_error)?;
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
    axlauncher_state::locations::load_locations(data).is_ok_and(|saved| {
        saved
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

fn profile_target(profile: &Profile) -> Option<GameTarget> {
    let game = profile.map_game(|game| game)?;
    Some(GameTarget {
        minecraft: game.minecraft.clone(),
        loader: game.loader.as_ref().map(|loader| loader.kind.clone()),
    })
}

fn enabled_shader_mod(file: &profile::Resource, loader: &str) -> bool {
    let Some((_, name)) = file.relative_path.rsplit_once('/') else {
        return false;
    };
    file.enabled == Some(true)
        && name
            .to_ascii_lowercase()
            .strip_prefix(loader)
            .is_some_and(|suffix| suffix.starts_with(['-', '_', '.']))
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/core/src/desktop/events/content/instance.rs"]
mod tests;
