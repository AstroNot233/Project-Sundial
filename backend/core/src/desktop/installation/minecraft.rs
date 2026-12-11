// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axlauncher_domain::pack::{PackLink, PackLock};
use axlauncher_minecraft_instances::{StagedInstance, check_writable_tree};
use axlauncher_state::MinecraftRoot;
use axlauncher_storage::{GameAccess, GameDir, GameLayout, ManagedFile};

use crate::desktop::instance_model::{InstanceKey, InstanceRoot};
use crate::desktop::instances::{
    CommitSelection, DesktopInstances, InstanceChange, InstanceCreation,
};

use super::*;

/// A pack's files can be staged before the installer touches the shared game tree.
pub struct StagedMinecraftPack {
    target: NativeStage,
}

impl StagedMinecraftPack {
    pub(in crate::desktop) fn instance_id(&self) -> InstanceId {
        self.target.instance()
    }
    pub fn new(data: &DataDir, root: &MinecraftRoot, name: &str) -> Result<Self, String> {
        let target = NativeStage::new(data, root, name, false)?;
        Ok(Self { target })
    }

    pub(in crate::desktop) fn for_upgrade(
        data: &DataDir,
        root: &MinecraftRoot,
        name: &str,
    ) -> Result<Self, String> {
        Ok(Self {
            target: NativeStage::new(data, root, name, true)?,
        })
    }

    pub(in crate::desktop) fn upgrade_payload(&self) -> PathBuf {
        self.target.upgrade_payload()
    }

    pub(in crate::desktop) fn upgrade_stage(
        &self,
        data: &DataDir,
        target: &InstallTarget,
    ) -> Result<&StagedInstance, String> {
        self.target.upgrade_for(data, target.is_loader())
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
        pack: Option<(&PackLink, &PackLock)>,
    ) -> Result<PathBuf, String> {
        let mut staged = self.target;
        let instances = staged.instances(data, events);
        let commit = instances
            .begin_change(CommitSelection::MayChange)
            .map_err(|error| error.to_string())?;
        let _lock = staged.lock(data)?;
        let instance = staged.instance();
        if let Some((link, lock)) = pack {
            staged.set_pack(link, lock)?;
        }
        let path = staged.publish(data, target.0.game_version(), target.is_loader(), None)?;
        commit.publish_caused(
            Some(instance),
            InstanceChange::Created(InstanceCreation::Modpack),
            Some(cause),
        );
        Ok(path)
    }
}

struct NativeStage {
    stage: StagedInstance,
    directory: PathBuf,
    tree: GameDir,
    root: MinecraftRoot,
    name: String,
    data_root: PathBuf,
}

impl NativeStage {
    fn upgrade_payload(&self) -> PathBuf {
        ManagedFile::MinecraftUpgradePayload.path(self.stage.staging())
    }

    fn upgrade_for(&self, data: &DataDir, loader: bool) -> Result<&StagedInstance, String> {
        require_registration(data, &self.root)?;
        self.check_inputs(loader)?;
        Ok(&self.stage)
    }

    fn set_pack(&mut self, link: &PackLink, lock: &PackLock) -> Result<(), String> {
        self.stage
            .set_pack(link, lock)
            .map_err(|error| error.to_string())
    }

    fn new(
        data: &DataDir,
        root: &MinecraftRoot,
        name: &str,
        upgrade: bool,
    ) -> Result<Self, String> {
        require_registration(data, root)?;
        let tree = GameDir::new(
            root.path(),
            GameLayout::Minecraft {
                launcher_cache: data.path(DataPath::Cache).to_owned(),
            },
        );
        let stage = if upgrade {
            StagedInstance::for_upgrade(tree.clone(), name)
        } else {
            StagedInstance::new(tree.clone(), name)
        }
        .map_err(|error| error.to_string())?;
        let directory = stage.directory();
        Ok(Self {
            stage,
            directory,
            tree,
            root: root.clone(),
            name: name.to_owned(),
            data_root: data.identity().to_owned(),
        })
    }

    fn directory(&self) -> &Path {
        &self.directory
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

    fn instances(&self, data: &DataDir, events: &DesktopEvents) -> DesktopInstances {
        DesktopInstances::bind(
            data.clone(),
            events,
            InstanceRoot::Minecraft(self.root.clone()),
        )
    }

    fn instance(&self) -> InstanceId {
        InstanceKey::Minecraft {
            root: self.root.id(),
            folder: self.name.clone(),
        }
        .id()
    }

    fn lock(&self, data: &DataDir) -> Result<Arc<[File]>, String> {
        if self.data_root != data.identity() {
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

    fn worker_target(&self) -> worker::MinecraftInstall {
        worker::MinecraftInstall::staged(
            &self.tree,
            self.name.clone(),
            self.stage.staging().to_owned(),
        )
    }

    fn publish(
        self,
        data: &DataDir,
        base: &str,
        loader_expected: bool,
        stages: Option<&TaskStages>,
    ) -> Result<PathBuf, String> {
        require_registration(data, &self.root)?;
        self.check_inputs(loader_expected)?;
        if let Some(stages) = stages {
            begin_publish(stages)?;
        }
        self.stage.publish(base).map_err(|error| error.to_string())
    }

    fn check_inputs(&self, loader_expected: bool) -> Result<(), String> {
        if loader_expected
            && !ManagedFile::MinecraftLoaderInput
                .path(self.stage.staging())
                .is_file()
        {
            return Err("The loader did not produce a staged version document.".into());
        }
        Ok(())
    }
}

impl InstallRequest {
    /// Restores files in the instance's registered root from its installed version.
    pub fn repair_minecraft(
        self,
        instance: &Instance,
        report: impl FnMut(Progress),
    ) -> Result<(), String> {
        let setup = repair_command(&self.data, self.target.1.as_deref(), instance);
        self.with_instance(Some(instance.id())).run(
            InstallPurpose::Repair,
            report,
            |command| setup.map(|(job, lock)| command.with_minecraft(job, lock)),
            |result, stages| result.and_then(|_| finish_without_publish(stages)),
        )
    }

    /// Installs and publishes a named version in a registered root.
    pub fn install_minecraft(
        self,
        root: &MinecraftRoot,
        name: &str,
        report: impl FnMut(Progress),
    ) -> Result<PathBuf, String> {
        let staged = match NativeStage::new(&self.data, root, name, false) {
            Ok(staged) => staged,
            Err(error) => return self.reject_new_instance(error),
        };
        self.install_stage(staged, report)
    }

    pub(super) fn reject_new_instance(mut self, error: String) -> Result<PathBuf, String> {
        if let Some(terminal) = self.terminal.take() {
            Observation::new(
                &self.events,
                self.scope,
                terminal,
                InstallPurpose::NewInstance,
                self.instance,
                false,
            )
            .finish(InstallOutcome::Failed, None, Some(error.clone()));
        }
        Err(error)
    }

    fn install_stage(
        self,
        staged: NativeStage,
        report: impl FnMut(Progress),
    ) -> Result<PathBuf, String> {
        let instances = staged.instances(&self.data, &self.events);
        let commit = match instances.begin_change(CommitSelection::MayChange) {
            Ok(commit) => commit,
            Err(error) => return self.reject_new_instance(error.to_string()),
        };
        let lock = match staged.lock(&self.data) {
            Ok(lock) => lock,
            Err(error) => return self.reject_new_instance(error),
        };
        let instance = staged.instance();
        let target = staged.worker_target();
        let base = self.target.0.game_version().to_owned();
        let loader_expected = self.target.is_loader();
        let data = self.data.clone();
        self.with_instance(Some(instance)).run(
            InstallPurpose::NewInstance,
            report,
            |command| Ok(command.with_minecraft(target, Arc::clone(&lock))),
            |installed, stages| {
                installed?;
                let path = staged.publish(&data, &base, loader_expected, Some(stages))?;
                commit.publish(
                    Some(instance),
                    InstanceChange::Created(InstanceCreation::New),
                );
                Ok(path)
            },
        )
    }
}

fn repair_command(
    data: &DataDir,
    target: Option<&str>,
    instance: &Instance,
) -> Result<(worker::MinecraftInstall, Arc<[File]>), String> {
    if target != Some(instance.name()) {
        return Err("The repair request does not match this Minecraft instance.".into());
    }
    let location = instance.location();
    let root = location
        .registered_root()
        .ok_or("A Minecraft instance is required.")?;
    let tree = location.tree();
    require_registration(data, root)?;
    check_writable_tree(tree).map_err(|error| error.to_string())?;
    let folder = instance.name();
    let directory = location.working_directory();
    let lock = |access| {
        tree.lock(access)
            .map_err(|error| format!("Cannot reserve this Minecraft instance for repair: {error}"))
    };
    let locks = Arc::new([
        lock(GameAccess::Install)?,
        lock(GameAccess::EditVersion(folder))?,
        lock(GameAccess::EditContent(directory))?,
    ]);
    let job = worker::MinecraftInstall::repair(tree, folder.to_owned(), directory.to_path_buf());
    Ok((job, locks))
}

fn require_registration(data: &DataDir, root: &MinecraftRoot) -> Result<(), String> {
    let current =
        axlauncher_state::locations::load_locations(data).map_err(|error| error.to_string())?;
    if current
        .minecraft_roots()
        .any(|registered| registered == root)
    {
        return Ok(());
    }
    Err("This Minecraft root is no longer registered.".into())
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/installation/minecraft.rs"]
mod tests;
