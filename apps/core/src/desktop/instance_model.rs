// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::GameLayout;
use std::collections::HashMap;
use std::ffi::OsString;
use std::hash::{BuildHasher, RandomState};
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::SystemTime;
use std::{fs, io};

use axlauncher_domain::memory::MaximumHeap;
use axlauncher_event::EventScope;
use axlauncher_minecraft_instances as minecraft;
use axlauncher_spi::LoaderKind;
use axlauncher_state::{
    MinecraftRoot,
    profile::{self, DiscoveredProfile, Profile},
};
use axlauncher_storage::{DataDir, DataPath, GameDir, ManagedFile, is_real_directory};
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

impl InstanceId {
    pub fn from_profile(id: &str) -> Option<Self> {
        Uuid::try_parse(id)
            .ok()
            .map(|id| InstanceKey::Profile(id).id())
    }
}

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

    pub fn revision(&self, data: &DataDir, events: &DesktopEvents) -> u64 {
        events.root_events(self.path(data)).instance_revision()
    }

    pub fn registered(
        settings: Option<&axlauncher_state::SettingsData>,
    ) -> impl Iterator<Item = Self> + '_ {
        let registered = settings
            .into_iter()
            .flat_map(axlauncher_state::SettingsData::minecraft_roots);
        std::iter::once(Self::Workspace).chain(registered.cloned().map(Self::Minecraft))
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
    pub fn location(&self) -> InstanceLocation<'_> {
        InstanceLocation { instance: self }
    }

    pub fn name(&self) -> &str {
        match &self.data {
            InstanceData::Profile(entry) => &entry.profile.instance.name,
            InstanceData::Minecraft(entry) => entry.folder(),
        }
    }

    pub fn profile(&self) -> Option<&Profile> {
        self.profile_entry().map(|entry| &entry.profile)
    }

    pub fn refresh_profile(&mut self) {
        if let InstanceData::Profile(entry) = &mut self.data
            && let Ok(Some(profile)) = profile::read(&entry.directory)
            && profile.id() == entry.profile.id()
        {
            entry.profile = profile;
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
                let game = self.game().and_then(native_content_target);
                Some(ContentInstance::minecraft(
                    entry.directory().to_owned(),
                    location.minecraft_root_id()?,
                    entry.content(&self.tree),
                    game,
                    entry.settings().source().is_some(),
                ))
            }
        }
    }

    pub fn game(&self) -> Option<GameDescriptor<'_>> {
        match &self.data {
            InstanceData::Profile(entry) => entry
                .profile
                .game()
                .map(|game| GameDescriptor::profile(game, entry.profile.memory())),
            InstanceData::Minecraft(entry) => Some(GameDescriptor::minecraft(entry)),
        }
    }
}

/// The paths and root association of a desktop instance.
pub struct InstanceLocation<'a> {
    instance: &'a Instance,
}

impl<'a> InstanceLocation<'a> {
    pub fn tree(&self) -> &'a GameDir {
        &self.instance.tree
    }

    pub fn belongs_to(&self, root: &InstanceRoot) -> bool {
        &self.instance.root == root
    }

    pub(in crate::desktop) fn minecraft_root_id(&self) -> Option<Uuid> {
        match &self.instance.root {
            InstanceRoot::Workspace => None,
            InstanceRoot::Minecraft(root) => Some(root.id()),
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
            InstanceData::Minecraft(entry) => Some(entry.settings().isolated()),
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

    fn minecraft(entry: &'a minecraft::Instance) -> Self {
        Self {
            memory: entry.settings().memory(),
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

fn native_content_target(
    game: GameDescriptor<'_>,
) -> Option<axlauncher_instance_content::targets::GameTarget> {
    Some(axlauncher_instance_content::targets::GameTarget {
        minecraft: game.base()?.to_owned(),
        loader: game.loader().map(|loader| loader.kind().to_owned()),
    })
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
    directory_snapshot: InstanceDirectorySnapshot,
}

impl InstanceDiscovery {
    pub fn directory_snapshot(&self) -> &InstanceDirectorySnapshot {
        &self.directory_snapshot
    }

    pub fn refresh_installed_profile(&mut self, directory: &Path) -> bool {
        let Some(entry) = self
            .instances
            .iter_mut()
            .find(|entry| entry.location().directory() == directory)
        else {
            return false;
        };
        entry.refresh_profile();
        self.directory_snapshot = InstanceDirectorySnapshot::default();
        true
    }
}

/// The directory metadata captured before one root scan.
#[derive(Clone, Debug, Default)]
pub struct InstanceDirectorySnapshot(Arc<Option<DirectoryStamp>>);

impl InstanceDirectorySnapshot {
    /// Whether a background result still belongs to the published scan.
    pub fn same_scan(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// Scans a root only when its directory metadata differs or is unavailable.
    pub fn discover_if_changed(
        &self,
        data: &DataDir,
        root: &InstanceRoot,
    ) -> Option<InstanceDiscovery> {
        let current = Self::read(data, root);
        if current.0.is_some() && self.0 == current.0 {
            return None;
        }
        Some(discover_with_directories(data, root, current))
    }

    fn read(data: &DataDir, root: &InstanceRoot) -> Self {
        let stamp = match root {
            InstanceRoot::Workspace => DirectoryStamp::read(data.path(DataPath::Profiles)),
            InstanceRoot::Minecraft(root) => DirectoryStamp::minecraft(&minecraft_tree(data, root)),
        };
        Self(Arc::new(stamp.ok()))
    }
}

#[derive(Debug, PartialEq, Eq)]
enum DirectoryStamp {
    Missing,
    Present(SystemTime, HashMap<OsString, SystemTime>),
}

impl DirectoryStamp {
    fn minecraft(tree: &GameDir) -> io::Result<Self> {
        let stamp = Self::read(tree.versions())?;
        if stamp == Self::Missing && !tree.root().metadata()?.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Ok(stamp)
    }

    fn read(path: &Path) -> io::Result<Self> {
        let metadata = match path.symlink_metadata() {
            Ok(metadata) if is_real_directory(&metadata) => metadata,
            Ok(_) => return Err(io::ErrorKind::NotADirectory.into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::Missing),
            Err(error) => return Err(error),
        };
        let children = fs::read_dir(path)?
            .filter_map(|entry| Self::child_stamp(entry).transpose())
            .collect::<io::Result<_>>()?;
        Ok(Self::Present(metadata.modified()?, children))
    }

    fn child_stamp(entry: io::Result<fs::DirEntry>) -> io::Result<Option<(OsString, SystemTime)>> {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            return Ok(None);
        }
        // Windows directory enumeration can return a cached write time.
        let metadata = entry.path().symlink_metadata()?;
        if !is_real_directory(&metadata) {
            return Ok(None);
        }
        Ok(Some((entry.file_name(), metadata.modified()?)))
    }
}

pub fn discover_root(data: &DataDir, root: &InstanceRoot) -> InstanceDiscovery {
    discover_with_directories(data, root, InstanceDirectorySnapshot::read(data, root))
}

fn discover_with_directories(
    data: &DataDir,
    root: &InstanceRoot,
    directory_snapshot: InstanceDirectorySnapshot,
) -> InstanceDiscovery {
    match root {
        InstanceRoot::Workspace => {
            let result = profile::discover(data.path(DataPath::Profiles));
            InstanceDiscovery {
                directory_snapshot,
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
            let tree = minecraft_tree(data, root);
            match minecraft::discover(&tree) {
                Ok(discovery) => {
                    let (rows, mut issues) = discovery.into_parts();
                    issues.extend(rows.iter().flat_map(|entry| entry.issues().iter().cloned()));
                    let instances = rows
                        .into_iter()
                        .map(|entry| Instance::minecraft(root, &tree, entry))
                        .collect();
                    InstanceDiscovery {
                        instances,
                        issues,
                        directory_snapshot,
                    }
                }
                Err(error) => InstanceDiscovery {
                    directory_snapshot,
                    instances: Vec::new(),
                    issues: vec![format!("{}: {error}", root.path().display())],
                },
            }
        }
    }
}

fn minecraft_tree(data: &DataDir, root: &MinecraftRoot) -> GameDir {
    GameDir::new(
        root.path(),
        GameLayout::Minecraft {
            launcher_cache: data.path(DataPath::Cache).to_path_buf(),
        },
    )
}

#[cfg(test)]
#[path = "../../../../tests/apps/core/src/desktop/instance_model.rs"]
mod tests;
