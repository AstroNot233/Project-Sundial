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

pub(in crate::desktop::modpacks) enum Publication {
    Settled(ModpackTerminalOutcome),
    NeedsFiles {
        pending: Box<PendingInstall>,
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
    ) -> Publication {
        let Self { pending, error, .. } = self;
        let task = pending.owner.stages();
        if task.cancellation().is_cancelled() {
            return pending.cancel();
        }
        let (None, true, Some(version), Some(upgrade), Some(link)) = (
            &error,
            pending.pack.is_ready(),
            &pending.version,
            &pending.upgrade,
            &pending.link,
        ) else {
            return pending.suspend(error);
        };
        let input = super::super::upgrade::PublicationInput {
            data: &pending.data,
            events,
            pack: &pending.pack,
            link,
            game: &pending.game,
            version,
            task: &task,
        };
        let (outcome, terminal) = match super::super::upgrade::publish(input, upgrade) {
            Ok(terminal) => (TaskOutcome::Completed, terminal),
            Err(_) if task.cancellation().is_cancelled() => return pending.cancel(),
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
        pending.owner.finish(outcome);
        Publication::Settled(terminal)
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
    ) -> Publication {
        let Self {
            pending,
            folder,
            error,
        } = self;
        let task = pending.owner.stages();
        if task.cancellation().is_cancelled() {
            return pending.cancel();
        }
        let (None, true, Some(version)) = (&error, pending.pack.is_ready(), &pending.version)
        else {
            return pending.suspend(error);
        };
        let lock = match pending
            .link
            .as_ref()
            .map(|_| pending.pack.pack_lock(&task.cancellation()))
            .transpose()
        {
            Ok(lock) => lock,
            Err(_) if task.cancellation().is_cancelled() => return pending.cancel(),
            Err(error) => return pending.suspend(Some(error)),
        };
        if !task.begin_commit() {
            return pending.cancel();
        }
        task.stage(StageKind::Publish).start();
        if pending.native_name.is_some() {
            return pending.publish_minecraft(native_publisher, lock.as_ref());
        }
        let instances = bind_instances(pending.data.clone());
        match pending.pack.publish(
            &instances,
            &pending.game,
            version,
            &folder,
            metadata,
            pending.pack_record(lock.as_ref()),
        ) {
            Ok((_, instance)) => pending.complete(instance),
            Err(failure) => {
                task.abort_commit();
                task.reset_stage(StageKind::Publish);
                pending.suspend(Some(failure))
            }
        }
    }
}

impl PendingInstall {
    fn pack_record<'a>(
        &'a self,
        lock: Option<&'a PackLock>,
    ) -> Option<(&'a PackLink, &'a PackLock)> {
        self.link.as_ref().zip(lock)
    }

    fn cancel(self) -> Publication {
        self.owner.finish(TaskOutcome::Cancelled);
        Publication::Settled(ModpackTerminalOutcome::Cancelled)
    }

    fn complete(self, instance: InstanceId) -> Publication {
        let root_data_packs = self.pack.has_root_data_packs();
        self.owner.finish(TaskOutcome::Completed);
        Publication::Settled(ModpackTerminalOutcome::Installed {
            root_data_packs,
            instance,
        })
    }

    fn suspend(mut self, error: Option<String>) -> Publication {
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
    ) -> Publication {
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
