// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axlauncher_minecraft_instances::StagedInstance;
use axlauncher_state::MinecraftRoot;
use axlauncher_storage::{GameDir, GameLayout, ManagedFile};

use crate::desktop::instance_model::{InstanceKey, InstanceRoot};
use crate::desktop::instances::{
    CommitSelection, DesktopInstances, InstanceChange, InstanceCreation,
};

use super::*;

pub use axlauncher_minecraft_instances::Source as MinecraftPackSource;

/// A pack's files can be staged before the installer touches the shared game tree.
pub struct StagedMinecraftPack {
    target: NativeStage,
}

impl StagedMinecraftPack {
    pub fn new(
        data: &DataDir,
        root: &MinecraftRoot,
        name: &str,
        source: MinecraftPackSource,
    ) -> Result<Self, String> {
        let target = NativeStage::new(data, root, name)?;
        target.set_source(source)?;
        Ok(Self { target })
    }

    pub fn directory(&self) -> &Path {
        self.target.directory()
    }

    #[cfg(test)]
    pub(in crate::desktop) fn staging_path(&self) -> &Path {
        self.target.stage.staging()
    }

    pub fn check_pack_path(&self, relative: &str) -> std::io::Result<()> {
        self.target.check_pack_path(relative)
    }

    pub(super) fn configure(
        &self,
        data: &DataDir,
        command: worker::Command,
    ) -> Result<worker::Command, String> {
        let lock = self.target.lock(data)?;
        Ok(command.with_minecraft(self.target.worker_target(), lock))
    }

    /// Publishes a prepared pack under a fresh root install lock.
    pub(in crate::desktop) fn publish(
        self,
        data: &DataDir,
        events: &DesktopEvents,
        target: &InstallTarget,
        cause: &axlauncher_event::EventMetadata,
    ) -> Result<PathBuf, String> {
        let staged = self.target;
        let instances = staged.instances(data, events);
        let commit = instances
            .begin_change(CommitSelection::MayChange)
            .map_err(|error| error.to_string())?;
        let _lock = staged.lock(data)?;
        let instance = staged.instance();
        let path = staged.publish(data, target.0.game_version(), target.is_loader(), || true)?;
        commit.publish_caused(
            Some(instance),
            InstanceChange::Created(InstanceCreation::Modpack),
            Some(cause),
        );
        Ok(path)
    }
}

pub(super) struct NativeStage {
    stage: StagedInstance,
    directory: PathBuf,
    tree: GameDir,
    root: MinecraftRoot,
    name: String,
    data_root: PathBuf,
}

impl NativeStage {
    pub(super) fn new(data: &DataDir, root: &MinecraftRoot, name: &str) -> Result<Self, String> {
        require_registration(data, root)?;
        let tree = GameDir::new(
            root.path(),
            GameLayout::Minecraft {
                launcher_cache: data.path(DataPath::Cache).to_owned(),
            },
        );
        let stage = StagedInstance::new(tree.clone(), name).map_err(|error| error.to_string())?;
        let directory = stage.directory();
        Ok(Self {
            stage,
            directory,
            tree,
            root: root.clone(),
            name: name.to_owned(),
            data_root: data.path(DataPath::Root).to_owned(),
        })
    }

    fn directory(&self) -> &Path {
        &self.directory
    }

    fn set_source(&self, source: MinecraftPackSource) -> Result<(), String> {
        self.stage
            .set_source(source)
            .map_err(|error| error.to_string())
    }

    fn check_pack_path(&self, relative: &str) -> std::io::Result<()> {
        if self.stage.accepts_pack_path(relative) {
            return Ok(());
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("The pack file {relative} conflicts with the Minecraft version files."),
        ))
    }

    pub(super) fn instances(&self, data: &DataDir, events: &DesktopEvents) -> DesktopInstances {
        DesktopInstances::bind(
            data.clone(),
            events,
            InstanceRoot::Minecraft(self.root.clone()),
        )
    }

    pub(super) fn instance(&self) -> InstanceId {
        InstanceKey::Minecraft {
            root: self.root.id(),
            folder: self.name.clone(),
        }
        .id()
    }

    pub(super) fn lock(&self, data: &DataDir) -> Result<Arc<[File]>, String> {
        if self.data_root != data.path(DataPath::Root) {
            return Err("The launcher data directory changed while staging the instance.".into());
        }
        require_registration(data, &self.root)?;
        self.stage
            .check_destination()
            .map_err(|error| error.to_string())?;
        let lock = self
            .tree
            .lock(GameAccess::Install)
            .map_err(|error| error.to_string())?;
        self.stage
            .check_destination()
            .map_err(|error| error.to_string())?;
        Ok(Arc::new([lock]))
    }

    pub(super) fn worker_target(&self) -> worker::MinecraftInstall {
        worker::MinecraftInstall::staged(
            &self.tree,
            self.name.clone(),
            self.stage.staging().to_owned(),
        )
    }

    pub(super) fn publish(
        self,
        data: &DataDir,
        base: &str,
        loader_expected: bool,
        begin_commit: impl FnOnce() -> bool,
    ) -> Result<PathBuf, String> {
        require_registration(data, &self.root)?;
        if loader_expected
            && !ManagedFile::MinecraftLoaderInput
                .path(self.stage.staging())
                .is_file()
        {
            return Err("The loader did not produce a staged version document.".into());
        }
        if !begin_commit() {
            return Err("Installation cancelled.".into());
        }
        self.stage.publish(base).map_err(|error| error.to_string())
    }
}

fn require_registration(data: &DataDir, root: &MinecraftRoot) -> Result<(), String> {
    let current = SettingsClient::load(data).map_err(|error| error.to_string())?;
    if current
        .minecraft_roots()
        .any(|registered| registered == root)
    {
        return Ok(());
    }
    Err("This Minecraft root is no longer registered.".into())
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/src/desktop/installation/minecraft.rs"]
mod tests;
