// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;

use axlauncher_minecraft_instances::{NativePackSource, NativePackUpgrade};
use axlauncher_scheduler_backend::SchedulerError;
use axlauncher_state::MinecraftRoot;

use crate::desktop::{
    content::ContentClient,
    data::DataRoot,
    downloads::StageKind,
    installation::InstallTarget,
    instance_discovery::discover_root,
    instance_model::InstanceRoot,
    instance_settings::InstanceTarget,
    instances::{CommitSelection, DesktopInstances, InstanceChange},
    modpacks::{ModpackInstallError, ModpackTerminalOutcome},
};

use super::{
    AcceptedUpgrade, message,
    write::{PublicationInput, apply, drift},
};

pub(super) fn publish(
    input: PublicationInput<'_>,
    accepted: &AcceptedUpgrade,
    root: &MinecraftRoot,
    expected: &NativePackSource,
) -> Result<ModpackTerminalOutcome, ModpackInstallError> {
    let reviewed = &accepted.reviewed;
    let source = &reviewed.target.source;
    let stage = input
        .pack
        .minecraft_stage()
        .ok_or_else(|| message("The native upgrade stage is missing."))?;
    let target = InstallTarget::for_game(input.game)
        .ok_or_else(|| message("The target loader is unsupported."))?;
    let staged = stage.upgrade_stage(input.data, &target).map_err(message)?;
    let content = ContentClient::new(input.events).bind(DataRoot(input.data.clone()));
    let hold = content.hold_upgrade_source(source).map_err(message)?;
    let scope = InstanceRoot::Minecraft(root.clone());
    let instances = DesktopInstances::bind(input.data.clone(), input.events, scope.clone());
    let commits = instances
        .begin_change(CommitSelection::Preserve)
        .map_err(message)?;
    let upgrade = NativePackUpgrade::prepare(staged, expected).map_err(drift)?;
    let directory = staged.directory();
    let cancel = input.task.cancellation();
    reviewed
        .disk
        .verify(&directory, &reviewed.diff, || cancel.is_cancelled())?;
    let lock = apply(&input, &directory, accepted, &cancel)?;
    reviewed
        .disk
        .verify(source.directory(), &reviewed.diff, || cancel.is_cancelled())?;
    let publish = input.task.stage(StageKind::Publish);
    let published = upgrade.publish(&input.game.minecraft, input.link, &lock, || {
        let started = input.task.begin_commit();
        if started {
            publish.start();
        }
        started
    });
    let backup = published.map_err(drift)?.ok_or(SchedulerError::Cancelled)?;
    publish.done();
    drop(hold);
    let instance = stage.instance_id();
    commits.publish(Some(instance), InstanceChange::Upgraded);
    let backup_cleanup_failed =
        !accepted.decision.keeps_backup() && !remove_backup(&input, &scope, &backup);
    Ok(ModpackTerminalOutcome::Upgraded {
        instance,
        backup_cleanup_failed,
    })
}

fn remove_backup(input: &PublicationInput<'_>, scope: &InstanceRoot, path: &Path) -> bool {
    let backup = discover_root(input.data, scope)
        .instances
        .into_iter()
        .find(|entry| entry.location().directory() == path);
    let Some(target) = backup
        .as_ref()
        .and_then(|entry| InstanceTarget::from_instance(entry, input.data))
    else {
        tracing::warn!("could not discover the native modpack backup for cleanup");
        return false;
    };
    match target.delete(input.data, input.events) {
        Ok(_) => true,
        Err(error) => {
            tracing::warn!(%error, "could not remove the previous native modpack version");
            false
        }
    }
}
