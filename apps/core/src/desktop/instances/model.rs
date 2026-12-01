// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::GameLayout;
use std::hash::{BuildHasher, RandomState};
use std::path::Path;
use std::sync::OnceLock;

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

/// The stable identity of an instance within the launcher's settings.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum InstanceKey {
    Profile(Uuid),
    Minecraft { root: Uuid, folder: String },
}

/// A nonpersistent instance identifier suitable for desktop events.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct InstanceId(u64);

impl InstanceKey {
    pub fn id(&self) -> InstanceId {
        static KEYS: OnceLock<RandomState> = OnceLock::new();
        InstanceId(KEYS.get_or_init(RandomState::new).hash_one(self))
    }
}

/// The registered Minecraft tree or the managed workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstanceRoot {
    Workspace,
    Minecraft(MinecraftRoot),
}

impl InstanceRoot {
    pub fn path<'root>(&'root self, data: &'root DataDir) -> &'root Path {
        match self {
            Self::Workspace => data.path(DataPath::Workspace),
            Self::Minecraft(root) => root.path(),
        }
    }

    pub fn scope(&self, data: &DataDir, events: &DesktopEvents) -> EventScope {
        events.root_events(self.path(data)).scope().event_scope()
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
    pub(in crate::desktop) fn workspace(data: &DataDir, entry: DiscoveredProfile) -> Option<Self> {
        let id = Uuid::try_parse(entry.profile.id()).ok()?;
        let tree = if entry
            .profile
            .game()
            .is_some_and(profile::Game::is_runtime_isolated)
        {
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

    fn minecraft(root: &MinecraftRoot, tree: &GameDir, entry: minecraft::Instance) -> Self {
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

    pub fn key(&self) -> &InstanceKey {
        &self.key
    }
    pub fn id(&self) -> InstanceId {
        self.key.id()
    }
    pub fn root(&self) -> &InstanceRoot {
        &self.root
    }

    pub(in crate::desktop) fn minecraft_root_id(&self) -> Option<Uuid> {
        match &self.root {
            InstanceRoot::Workspace => None,
            InstanceRoot::Minecraft(root) => Some(root.id()),
        }
    }
    pub fn tree(&self) -> &GameDir {
        &self.tree
    }

    pub fn name(&self) -> &str {
        match &self.data {
            InstanceData::Profile(entry) => &entry.profile.instance.name,
            InstanceData::Minecraft(entry) => entry.folder(),
        }
    }

    pub fn directory(&self) -> &Path {
        match &self.data {
            InstanceData::Profile(entry) => &entry.directory,
            InstanceData::Minecraft(entry) => entry.directory(),
        }
    }

    pub fn working_directory(&self) -> &Path {
        match &self.data {
            InstanceData::Profile(entry) => &entry.directory,
            InstanceData::Minecraft(entry) => entry.working_directory(&self.tree),
        }
    }

    pub fn profile(&self) -> Option<&Profile> {
        self.profile_entry().map(|entry| &entry.profile)
    }

    pub(in crate::desktop) fn profile_entry(&self) -> Option<&DiscoveredProfile> {
        match &self.data {
            InstanceData::Profile(entry) => Some(entry),
            InstanceData::Minecraft(_) => None,
        }
    }

    pub fn memory(&self) -> Option<MaximumHeap> {
        match &self.data {
            InstanceData::Profile(entry) => entry.profile.memory(),
            InstanceData::Minecraft(entry) => entry.settings().memory(),
        }
    }

    pub fn issues(&self) -> &[String] {
        match &self.data {
            InstanceData::Profile(_) => &[],
            InstanceData::Minecraft(entry) => entry.issues(),
        }
    }

    pub fn game(&self) -> Option<GameDescriptor<'_>> {
        match &self.data {
            InstanceData::Profile(entry) => entry.profile.game().map(GameDescriptor::profile),
            InstanceData::Minecraft(entry) => Some(GameDescriptor::minecraft(entry)),
        }
    }
}

/// Minecraft and loader versions known for an instance.
pub struct GameDescriptor<'a> {
    base: Option<&'a str>,
    version: Option<&'a str>,
    loader: Option<LoaderDescriptor<'a>>,
}

impl<'a> GameDescriptor<'a> {
    fn profile(game: &'a profile::Game) -> Self {
        Self {
            base: Some(&game.minecraft),
            version: game.effective_version(),
            loader: game.loader.as_ref().map(|loader| LoaderDescriptor {
                kind: &loader.kind,
                build: loader.version.as_deref(),
            }),
        }
    }

    fn minecraft(entry: &'a minecraft::Instance) -> Self {
        Self {
            base: entry.game().minecraft(),
            version: Some(entry.folder()),
            loader: entry.game().loader().map(|loader| LoaderDescriptor {
                kind: loader_kind(loader.kind).as_str(),
                build: Some(&loader.build),
            }),
        }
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

fn loader_kind(kind: minecraft::LoaderKind) -> LoaderKind {
    match kind {
        minecraft::LoaderKind::Fabric => LoaderKind::Fabric,
        minecraft::LoaderKind::Quilt => LoaderKind::Quilt,
        minecraft::LoaderKind::Forge => LoaderKind::Forge,
        minecraft::LoaderKind::NeoForge => LoaderKind::NeoForge,
    }
}

/// One root's rows and the issues reported while discovering them.
#[derive(Debug, Default)]
pub struct InstanceDiscovery {
    pub instances: Vec<Instance>,
    pub issues: Vec<String>,
}

pub fn discover_root(data: &DataDir, root: &InstanceRoot) -> InstanceDiscovery {
    match root {
        InstanceRoot::Workspace => {
            let result = profile::discover(data.path(DataPath::Profiles));
            InstanceDiscovery {
                instances: result
                    .instances
                    .into_iter()
                    .filter_map(|entry| Instance::workspace(data, entry))
                    .collect(),
                issues: result
                    .issues
                    .into_iter()
                    .map(|issue| issue.to_string())
                    .collect(),
            }
        }
        InstanceRoot::Minecraft(root) => {
            let tree = GameDir::new(
                root.path(),
                GameLayout::Minecraft {
                    launcher_cache: (data.path(DataPath::Cache)).to_path_buf(),
                },
            );
            match minecraft::discover(&tree) {
                Ok(rows) => InstanceDiscovery {
                    instances: rows
                        .into_iter()
                        .map(|entry| Instance::minecraft(root, &tree, entry))
                        .collect(),
                    issues: Vec::new(),
                },
                Err(error) => InstanceDiscovery {
                    instances: Vec::new(),
                    issues: vec![format!("{}: {error}", root.path().display())],
                },
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/src/desktop/instances/model.rs"]
mod tests;
