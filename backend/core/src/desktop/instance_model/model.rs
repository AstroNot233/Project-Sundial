// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::GameLayout;
use std::path::Path;

use axlauncher_domain::memory::MaximumHeap;
use axlauncher_event::EventScope;
use axlauncher_minecraft_instances as minecraft;
use axlauncher_spi::LoaderKind;
use axlauncher_state::{
    MinecraftRoot,
    profile::{self, DiscoveredProfile, Profile},
};
use axlauncher_storage::{DataDir, DataPath, GameDir, ManagedFile};
use uuid::Uuid;

use crate::desktop::events::DesktopEvents;

pub use super::instance_snapshot::{InstanceDirectorySnapshot, WorkspaceEntryStamp};

pub use crate::desktop::instance_identity::{InstanceId, InstanceKey};

/// The registered Minecraft tree or the managed workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstanceRoot {
    Workspace,
    Minecraft(MinecraftRoot),
}

impl InstanceRoot {
    #[cfg(test)]
    fn path<'root>(&'root self, data: &'root DataDir) -> &'root Path {
        match self {
            Self::Workspace => data.path(DataPath::Workspace),
            Self::Minecraft(root) => root.path(),
        }
    }

    pub fn scope(&self, data: &super::data::DataRoot, events: &DesktopEvents) -> EventScope {
        self.events(&data.0, events).scope().event_scope()
    }

    pub fn state_version(
        &self,
        data: &super::data::DataRoot,
        events: &DesktopEvents,
    ) -> Option<std::num::NonZeroU64> {
        self.events(&data.0, events).state_version()
    }

    fn events(
        &self,
        data: &DataDir,
        events: &DesktopEvents,
    ) -> std::sync::Arc<super::events::RootEvents> {
        let path = match self {
            Self::Workspace => data.path(DataPath::Profiles),
            Self::Minecraft(root) => root.path(),
        };
        events.profile_events(path)
    }
}

/// One launcher instance projected into desktop actions and views.
#[derive(Debug, Clone)]
pub struct Instance {
    key: InstanceKey,
    root: InstanceRoot,
    tree: GameDir,
    data: InstanceData,
}

#[derive(Debug, Clone)]
enum InstanceData {
    Profile(DiscoveredProfile),
    Minecraft(minecraft::Instance),
}

impl Instance {
    pub fn pack_link(&self) -> Option<&axlauncher_domain::pack::PackLink> {
        match &self.data {
            InstanceData::Profile(entry) => entry.profile.map_pack(|link| link),
            InstanceData::Minecraft(entry) => entry.settings()?.pack(),
        }
    }
    pub(in crate::desktop) fn workspace(data: &DataDir, entry: DiscoveredProfile) -> Option<Self> {
        let id = Uuid::try_parse(entry.profile.id()).ok()?;
        let tree = if entry.profile.map_game(profile::Game::is_runtime_isolated) == Some(true) {
            GameDir::new(
                ManagedFile::InstanceRuntime.path(&entry.directory),
                GameLayout::Axolotl,
            )
        } else {
            data.game().clone()
        };
        Some(Self {
            key: InstanceKey::Profile(id),
            root: InstanceRoot::Workspace,
            tree,
            data: InstanceData::Profile(entry),
        })
    }

    pub(super) fn minecraft(
        root: &MinecraftRoot,
        tree: &GameDir,
        entry: minecraft::Instance,
    ) -> Self {
        let key = InstanceKey::Minecraft {
            root: root.id(),
            folder: entry.folder().into(),
        };
        Self {
            key,
            root: InstanceRoot::Minecraft(root.clone()),
            tree: tree.clone(),
            data: InstanceData::Minecraft(entry),
        }
    }

    pub fn id(&self) -> InstanceId {
        self.key.id()
    }
    pub fn location(&self) -> InstanceLocation<'_> {
        InstanceLocation { instance: self }
    }

    pub fn name(&self) -> &str {
        match &self.data {
            InstanceData::Profile(entry) => entry.profile.name(),
            InstanceData::Minecraft(entry) => entry.folder(),
        }
    }

    pub(in crate::desktop) fn profile(&self) -> Option<&Profile> {
        self.profile_entry().map(|entry| &entry.profile)
    }

    pub fn profile_id(&self) -> Option<&str> {
        self.profile().map(Profile::id)
    }

    pub(in crate::desktop) fn reveal_folder(
        &self,
        data: &super::data::DataRoot,
    ) -> std::io::Result<()> {
        let directory = self.location().directory();
        match self.profile_id() {
            Some(id) => profile::open_folder(&data.0, directory, id),
            None => axlauncher_storage::open_folder(directory),
        }
    }

    fn profile_entry(&self) -> Option<&DiscoveredProfile> {
        match &self.data {
            InstanceData::Profile(entry) => Some(entry),
            InstanceData::Minecraft(_) => None,
        }
    }

    pub fn content_instance(&self) -> Option<crate::desktop::content::ContentInstance> {
        use crate::desktop::content::ContentInstance;

        match &self.data {
            InstanceData::Profile(entry) => Some(ContentInstance::new(entry)),
            InstanceData::Minecraft(entry) => {
                let location = self.location();
                let game = self.game().and_then(content_target);
                Some(ContentInstance::minecraft(
                    entry.directory().to_owned(),
                    location.registered_root()?.id(),
                    entry.content(&self.tree),
                    game,
                    entry.game().uses_optifine(),
                    entry.settings()?.pack().is_some(),
                ))
            }
        }
    }

    pub fn game(&self) -> Option<GameDescriptor<'_>> {
        match &self.data {
            InstanceData::Profile(entry) => entry
                .profile
                .map_game(|game| GameDescriptor::profile(game, entry.profile.memory())),
            InstanceData::Minecraft(entry) => {
                Some(GameDescriptor::minecraft(entry, entry.settings()?.memory()))
            }
        }
    }
}

/// The paths and root association of a desktop instance.
pub struct InstanceLocation<'a> {
    instance: &'a Instance,
}

impl<'a> InstanceLocation<'a> {
    pub fn game_root(&self) -> &'a Path {
        self.instance.tree.root()
    }

    pub fn tree(&self) -> &'a GameDir {
        &self.instance.tree
    }

    pub fn belongs_to(&self, root: &InstanceRoot) -> bool {
        &self.instance.root == root
    }

    pub(in crate::desktop) fn registered_root(&self) -> Option<&'a MinecraftRoot> {
        match &self.instance.root {
            InstanceRoot::Minecraft(root) => Some(root),
            InstanceRoot::Workspace => None,
        }
    }

    pub fn label(&self, workspace: &str) -> String {
        match &self.instance.root {
            InstanceRoot::Workspace => workspace.to_owned(),
            InstanceRoot::Minecraft(root) => root.path().display().to_string(),
        }
    }

    pub fn directory(&self) -> &'a Path {
        match &self.instance.data {
            InstanceData::Profile(entry) => &entry.directory,
            InstanceData::Minecraft(entry) => entry.directory(),
        }
    }

    pub fn working_directory(&self) -> &'a Path {
        match &self.instance.data {
            InstanceData::Profile(entry) => &entry.directory,
            InstanceData::Minecraft(entry) => entry.working_directory(&self.instance.tree),
        }
    }

    pub fn minecraft_isolated(&self) -> Option<bool> {
        match &self.instance.data {
            InstanceData::Profile(_) => None,
            InstanceData::Minecraft(entry) => entry.settings().map(minecraft::Settings::isolated),
        }
    }
}

/// Minecraft and loader versions known for an instance.
pub struct GameDescriptor<'a> {
    base: Option<&'a str>,
    version: Option<&'a str>,
    loader: Option<LoaderDescriptor<'a>>,
    memory: Option<MaximumHeap>,
}

impl<'a> GameDescriptor<'a> {
    fn profile(game: &'a profile::Game, memory: Option<MaximumHeap>) -> Self {
        Self {
            memory,
            base: Some(&game.minecraft),
            version: game.effective_version(),
            loader: game.loader.as_ref().map(|loader| LoaderDescriptor {
                kind: &loader.kind,
                build: loader.version.as_deref(),
            }),
        }
    }

    fn minecraft(entry: &'a minecraft::Instance, memory: Option<MaximumHeap>) -> Self {
        Self {
            memory,
            base: entry.game().minecraft(),
            version: Some(entry.folder()),
            loader: entry.game().loader().map(|loader| LoaderDescriptor {
                kind: loader_kind(loader.kind).as_str(),
                build: Some(&loader.build),
            }),
        }
    }

    pub fn memory(&self) -> Option<MaximumHeap> {
        self.memory
    }

    pub fn base(&self) -> Option<&'a str> {
        self.base
    }
    pub fn version(&self) -> Option<&'a str> {
        self.version
    }
    pub fn loader(&self) -> Option<&LoaderDescriptor<'a>> {
        self.loader.as_ref()
    }
}

pub struct LoaderDescriptor<'a> {
    kind: &'a str,
    build: Option<&'a str>,
}

impl<'a> LoaderDescriptor<'a> {
    pub fn kind(&self) -> &'a str {
        self.kind
    }
    pub fn build(&self) -> Option<&'a str> {
        self.build
    }
}

fn content_target(
    game: GameDescriptor<'_>,
) -> Option<axlauncher_instance_content::targets::GameTarget> {
    Some(axlauncher_instance_content::targets::GameTarget {
        minecraft: game.base()?.to_owned(),
        loader: game.loader().map(|loader| loader.kind().to_owned()),
    })
}

pub(super) fn loader_kind(kind: minecraft::LoaderKind) -> LoaderKind {
    match kind {
        minecraft::LoaderKind::Fabric => LoaderKind::Fabric,
        minecraft::LoaderKind::Quilt => LoaderKind::Quilt,
        minecraft::LoaderKind::Forge => LoaderKind::Forge,
        minecraft::LoaderKind::NeoForge => LoaderKind::NeoForge,
    }
}

/// One root's rows and the issues reported while discovering them.
#[derive(Clone, Debug, Default)]
pub struct InstanceDiscovery {
    pub instances: Vec<Instance>,
    pub issues: Vec<String>,
    directory_snapshot: InstanceDirectorySnapshot,
}

impl InstanceDiscovery {
    pub(super) fn new(
        instances: Vec<Instance>,
        issues: Vec<String>,
        directory_snapshot: InstanceDirectorySnapshot,
    ) -> Self {
        Self {
            instances,
            issues,
            directory_snapshot,
        }
    }

    pub fn directory_snapshot(&self) -> &InstanceDirectorySnapshot {
        &self.directory_snapshot
    }

    /// Marks the root so the next directory check reads it again in full.
    pub fn invalidate(&mut self) {
        self.directory_snapshot = InstanceDirectorySnapshot::default();
    }

    /// Replaces one workspace row and preserves the scan baseline for its neighbors.
    pub fn apply_entry(&mut self, instance: Instance, stamp: WorkspaceEntryStamp) {
        let directory = instance.location().directory();
        match self
            .instances
            .iter_mut()
            .find(|entry| entry.location().directory() == directory)
        {
            Some(entry) => {
                self.directory_snapshot
                    .apply_workspace_entry(directory, stamp);
                *entry = instance;
            }
            None => {
                self.invalidate();
                self.instances.push(instance);
            }
        }
        self.instances
            .sort_by(|a, b| match (a.profile_entry(), b.profile_entry()) {
                (Some(a), Some(b)) => profile::discovery_order(a, b),
                _ => std::cmp::Ordering::Equal,
            });
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/instance_model/model.rs"]
mod tests;
