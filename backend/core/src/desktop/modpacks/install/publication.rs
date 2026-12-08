// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::pack::{PackLink, PackLock};

use crate::desktop::{
    downloads::{NeedsAction, TaskOutcome},
    installation::{InstallTarget, StagedMinecraftPack},
    instance_model::InstanceId,
    instances::DesktopInstances,
};

use super::*;
use crate::desktop::modpacks::ModpackTerminalOutcome;

pub(in crate::desktop::modpacks) enum Publication<Pending> {
    Settled(ModpackTerminalOutcome),
    NeedsFiles {
        pending: Pending,
        manual_files: Vec<ManualFilePrompt>,
        error: Option<String>,
    },
}

impl PreparedInstall {
    pub(in crate::desktop::modpacks) fn is_upgrade(&self) -> bool {
        self.pending.is_upgrade()
    }

    pub(in crate::desktop::modpacks) fn publish_upgrade(
        self,
        events: &crate::desktop::events::DesktopEvents,
    ) -> Publication<Box<PendingInstall>> {
        self.pending.publish_upgrade(events, self.error)
    }

    pub(in crate::desktop::modpacks) fn publish(
        self,
        bind_instances: impl FnOnce(DataDir) -> DesktopInstances,
        native_publisher: impl FnOnce(
            StagedMinecraftPack,
            &DataDir,
            &InstallTarget,
            Option<(&PackLink, &PackLock)>,
        ) -> Result<InstanceId, String>,
        metadata: &EventMetadata,
    ) -> Publication<Box<PendingInstall>> {
        self.pending.publish(
            (self.folder, self.error),
            bind_instances,
            native_publisher,
            metadata,
        )
    }
}

impl PendingInstall {
    fn publish_upgrade(
        self,
        events: &crate::desktop::events::DesktopEvents,
        error: Option<String>,
    ) -> Publication<Box<PendingInstall>> {
        let task = self.owner.stages();
        if task.cancellation().is_cancelled() {
            return self.cancel();
        }
        let (None, true, Some(version), Some(upgrade), Some(link)) = (
            &error,
            self.pack.is_ready(),
            &self.version,
            &self.upgrade,
            &self.link,
        ) else {
            return self.suspend(error);
        };
        let input = super::super::upgrade::PublicationInput {
            data: &self.data,
            events,
            pack: &self.pack,
            link,
            game: &self.game,
            version,
            task: &task,
        };
        let (outcome, terminal) = match super::super::upgrade::publish(input, upgrade) {
            Ok(terminal) => (TaskOutcome::Completed, terminal),
            Err(_) if task.cancellation().is_cancelled() => return self.cancel(),
            Err(ModpackInstallError::UpgradeDrift) => {
                (TaskOutcome::Failed, ModpackTerminalOutcome::UpgradeDrift)
            }
            Err(error) => (
                TaskOutcome::Failed,
                ModpackTerminalOutcome::Failed {
                    reason: error.to_string(),
                },
            ),
        };
        self.owner.finish(outcome);
        Publication::Settled(terminal)
    }

    fn publish(
        self,
        (folder, error): (ProfileFolderName, Option<String>),
        bind_instances: impl FnOnce(DataDir) -> DesktopInstances,
        native_publisher: impl FnOnce(
            StagedMinecraftPack,
            &DataDir,
            &InstallTarget,
            Option<(&PackLink, &PackLock)>,
        ) -> Result<InstanceId, String>,
        metadata: &EventMetadata,
    ) -> Publication<Box<PendingInstall>> {
        let task = self.owner.stages();
        if task.cancellation().is_cancelled() {
            return self.cancel();
        }
        let (None, true, Some(version)) = (&error, self.pack.is_ready(), &self.version) else {
            return self.suspend(error);
        };
        let lock = match self
            .link
            .as_ref()
            .map(|_| self.pack.pack_lock(&task.cancellation()))
            .transpose()
        {
            Ok(lock) => lock,
            Err(_) if task.cancellation().is_cancelled() => return self.cancel(),
            Err(error) => return self.suspend(Some(error)),
        };
        if !task.begin_commit() {
            return self.cancel();
        }
        task.stage(StageKind::Publish).start();
        if self.native_name.is_some() {
            return self.publish_minecraft(native_publisher, lock.as_ref());
        }
        let instances = bind_instances(self.data.clone());
        match self.pack.publish(
            &instances,
            &self.game,
            version,
            &folder,
            metadata,
            self.pack_record(lock.as_ref()),
        ) {
            Ok((_, instance)) => self.complete(instance),
            Err(failure) => {
                task.abort_commit();
                task.reset_stage(StageKind::Publish);
                self.suspend(Some(failure))
            }
        }
    }
    fn pack_record<'a>(
        &'a self,
        lock: Option<&'a PackLock>,
    ) -> Option<(&'a PackLink, &'a PackLock)> {
        self.link.as_ref().zip(lock)
    }

    fn cancel(self) -> Publication<Box<PendingInstall>> {
        self.owner.finish(TaskOutcome::Cancelled);
        Publication::Settled(ModpackTerminalOutcome::Cancelled)
    }

    fn complete(self, instance: InstanceId) -> Publication<Box<PendingInstall>> {
        let root_data_packs = self.pack.has_root_data_packs();
        self.owner.finish(TaskOutcome::Completed);
        Publication::Settled(ModpackTerminalOutcome::Installed {
            root_data_packs,
            instance,
        })
    }

    fn suspend(mut self, error: Option<String>) -> Publication<Box<PendingInstall>> {
        let manual_files = self.pack.manual_files();
        let action = if manual_files.is_empty() {
            NeedsAction::Retry
        } else {
            NeedsAction::ManualFiles {
                count: manual_files.len(),
            }
        };
        if !self.owner.needs_action(action) {
            return self.cancel();
        }
        drop(self.workspace.take());
        Publication::NeedsFiles {
            pending: Box::new(self),
            manual_files,
            error,
        }
    }

    fn publish_minecraft(
        self,
        publish: impl FnOnce(
            StagedMinecraftPack,
            &DataDir,
            &InstallTarget,
            Option<(&PackLink, &PackLock)>,
        ) -> Result<InstanceId, String>,
        lock: Option<&PackLock>,
    ) -> Publication<Box<PendingInstall>> {
        let root_data_packs = self.pack.has_root_data_packs();
        let record = self.link.as_ref().zip(lock);
        let published = InstallTarget::for_game(&self.game)
            .ok_or_else(|| "No supported installer for this game.".to_owned())
            .and_then(|target| publish(self.pack.into_minecraft()?, &self.data, &target, record));
        match published {
            Ok(instance) => {
                self.owner.finish(TaskOutcome::Completed);
                Publication::Settled(ModpackTerminalOutcome::Installed {
                    root_data_packs,
                    instance,
                })
            }
            Err(reason) => {
                self.owner.finish(TaskOutcome::Failed);
                Publication::Settled(ModpackTerminalOutcome::Failed { reason })
            }
        }
    }
}
