// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

use axlauncher_domain::pack::{LockedFile, PackLink, PackLock, PackPath};
use axlauncher_modpack::upgrade::{Conflict, FileAction, UpgradeRow};
use axlauncher_scheduler_backend::SchedulerError;
use axlauncher_state::profile::{self, Game, Profile, StagedProfile};
use axlauncher_storage::{DataDir, DataPath, InstanceFiles};

use crate::desktop::{
    content::ContentClient,
    data::DataRoot,
    downloads::{StageKind, TaskStages},
    events::DesktopEvents,
    installation::InstallCancellation,
    instance_model::InstanceId,
    instances::{CommitSelection, DesktopInstances, InstanceChange},
};

use super::{
    AcceptedUpgrade, ModpackInstallError, ReviewedUpgrade, message, snapshot::actual_path,
};
use crate::desktop::modpacks::{
    ModpackTerminalOutcome, acquisition::StagedPack, lock::enabled_path,
};

pub(in crate::desktop::modpacks) struct PublicationInput<'a> {
    pub(in crate::desktop::modpacks) data: &'a DataDir,
    pub(in crate::desktop::modpacks) events: &'a DesktopEvents,
    pub(in crate::desktop::modpacks) pack: &'a StagedPack,
    pub(in crate::desktop::modpacks) link: &'a PackLink,
    pub(in crate::desktop::modpacks) game: &'a Game,
    pub(in crate::desktop::modpacks) version: &'a str,
    pub(in crate::desktop::modpacks) task: &'a TaskStages,
}

pub(super) fn publish_workspace(
    input: PublicationInput<'_>,
    accepted: &AcceptedUpgrade,
    expected: &Profile,
) -> Result<ModpackTerminalOutcome, ModpackInstallError> {
    let reviewed = &accepted.reviewed;
    let source = &reviewed.target.source;
    let content = ContentClient::new(input.events).bind(DataRoot(input.data.clone()));
    let hold = content.hold_upgrade_source(source).map_err(message)?;
    let cancel = input.task.cancellation();
    if content
        .upgrade_source_profile(source)
        .map_err(super::source_error)?
        != *expected
    {
        return Err(ModpackInstallError::UpgradeDrift);
    }
    let staged = StagedProfile::new(input.data.path(DataPath::Profiles))?;
    let name = expected.name();
    let (profile, snapshot) = staged
        .copy_for_upgrade(
            input.data,
            source.directory(),
            expected,
            name.to_owned(),
            input.game.clone(),
        )
        .map_err(drift)?;
    reviewed
        .disk
        .verify(staged.directory(), &reviewed.diff, || cancel.is_cancelled())?;
    let profile = profile.with_pack(input.link.clone());
    let lock = apply(&input, staged.directory(), accepted, &cancel)?;
    staged.stage_upgrade_pack_lock(&profile, &lock)?;
    verify_source(reviewed, &cancel)?;

    let instances = DesktopInstances::new(input.data.clone(), input.events);
    let commits = instances
        .begin_change(CommitSelection::Preserve)
        .map_err(message)?;
    let id = InstanceId::from_profile(expected.id())
        .ok_or_else(|| message("Invalid profile identity."))?;
    if !input.task.begin_commit() {
        return Err(SchedulerError::Cancelled.into());
    }
    let publish = input.task.stage(StageKind::Publish);
    publish.start();
    let backup_name = format!("{name} ({})", reviewed.target.installed.version_label);
    let result = staged
        .publish_upgrade_in_place(snapshot, profile, input.version, backup_name)
        .map_err(drift);
    publish.settle(result.is_ok());
    let backup = result?;
    drop(hold);
    commits.publish(Some(id), InstanceChange::Upgraded);
    let backup_cleanup_failed =
        !accepted.decision.keeps_backup() && !remove_backup(&instances, &backup);
    Ok(ModpackTerminalOutcome::Upgraded {
        instance: id,
        backup_cleanup_failed,
    })
}

fn verify_source(
    reviewed: &ReviewedUpgrade,
    cancel: &InstallCancellation,
) -> Result<(), ModpackInstallError> {
    let directory = reviewed.target.source.directory();
    reviewed
        .disk
        .verify(directory, &reviewed.diff, || cancel.is_cancelled())?;
    match profile::read_pack_lock(directory) {
        Ok(Some(lock)) if lock == reviewed.old => Ok(()),
        Ok(_) => Err(ModpackInstallError::UpgradeDrift),
        Err(profile::DiscoveryError::Read { source, .. })
            if source.kind() == io::ErrorKind::NotFound =>
        {
            Err(ModpackInstallError::UpgradeDrift)
        }
        Err(error) => Err(message(error)),
    }
}

fn remove_backup(instances: &DesktopInstances, backup: &std::path::Path) -> bool {
    let result = profile::read(backup)
        .map_err(|error| error.to_string())
        .and_then(|backup_profile| {
            let backup_profile =
                backup_profile.ok_or("The previous modpack profile is missing.")?;
            instances
                .delete(backup, backup_profile.id())
                .map_err(|error| error.to_string())
        });
    match result {
        Ok(_) => true,
        Err(error) => {
            tracing::warn!(%error, "could not remove the previous modpack version");
            false
        }
    }
}

pub(super) fn apply(
    input: &PublicationInput<'_>,
    directory: &Path,
    accepted: &AcceptedUpgrade,
    cancel: &InstallCancellation,
) -> Result<PackLock, ModpackInstallError> {
    let reviewed = &accepted.reviewed;
    let staged_lock = input.pack.pack_lock(cancel).map_err(message)?;
    let files = inputs(input.pack)?;
    let staged = InstanceFiles::new(directory);
    let mut lock = PackLock::default();
    let rows = &reviewed.diff.rows;
    let deletions = rows.iter().filter(|row| row.action == FileAction::Delete);
    let remaining = rows.iter().filter(|row| row.action != FileAction::Delete);
    for row in deletions.chain(remaining) {
        if cancel.is_cancelled() {
            return Err(SchedulerError::Cancelled.into());
        }
        let edit = Edit {
            staged: &staged,
            accepted,
            staged_lock: &staged_lock,
            files: &files,
            release: &input.link.archive_sha1,
        };
        if let Some((path, file)) = edit.apply(row)? {
            lock.files.insert(path.clone(), file);
        }
    }
    for path in &reviewed.incompatible {
        if !accepted.decision.keeps_incompatible(path) && !replaced_conflict(accepted, path) {
            let next = actual_path(&PackPath::parse(path).map_err(message)?, true)?;
            staged.rename(path, next.as_str())?;
        }
    }
    Ok(lock)
}

fn replaced_conflict(accepted: &AcceptedUpgrade, path: &str) -> bool {
    accepted.decision.uses_pack(path)
        && accepted.reviewed.diff.rows.iter().any(|row| {
            matches!(row.action, FileAction::Conflict(_))
                && row
                    .previous
                    .as_ref()
                    .is_some_and(|before| before.as_str() == path)
        })
}

fn inputs(pack: &StagedPack) -> Result<BTreeMap<PackPath, (PathBuf, bool)>, ModpackInstallError> {
    pack.paths()
        .map(|path| {
            let key = enabled_path(path).map_err(message)?;
            Ok((
                key,
                (
                    pack.staging_directory().join(path),
                    path.ends_with(".disabled"),
                ),
            ))
        })
        .collect()
}

struct Edit<'a> {
    staged: &'a InstanceFiles<'a>,
    accepted: &'a AcceptedUpgrade,
    staged_lock: &'a PackLock,
    files: &'a BTreeMap<PackPath, (PathBuf, bool)>,
    release: &'a str,
}

impl<'a> Edit<'a> {
    fn apply(
        &self,
        row: &'a UpgradeRow,
    ) -> Result<Option<(&'a PackPath, LockedFile)>, ModpackInstallError> {
        let reviewed = &self.accepted.reviewed;
        let previous = row.previous.as_ref();
        let use_pack = previous.is_some_and(|path| self.accepted.decision.uses_pack(path.as_str()));
        if matches!(row.action, FileAction::Keep { .. }) {
            return Ok(row
                .next
                .as_ref()
                .and_then(|path| self.unchanged(path))
                .map(|(path, file)| (path, file.clone())));
        }
        if row.action == FileAction::KeepMissing {
            return self.keep_missing(row).map(Some);
        }
        if matches!(row.action, FileAction::Conflict(_)) && !use_pack {
            return self.keep_local_edit(row);
        }
        let before = previous.and_then(|path| Some((path, reviewed.disk.present_mode(path)?)));
        match row.action {
            FileAction::Delete | FileAction::Conflict(Conflict::ModifiedRemoved) => {
                let (path, disabled) = before.ok_or_else(invalid_plan)?;
                let path = editable(path, disabled)?;
                self.staged.remove(path.as_str())?;
                Ok(None)
            }
            _ => self
                .install(row, before)
                .map(|(path, file)| Some((path, file.clone()))),
        }
    }

    fn keep_local_edit(
        &self,
        row: &'a UpgradeRow,
    ) -> Result<Option<(&'a PackPath, LockedFile)>, ModpackInstallError> {
        let Some(target) = row.next.as_ref() else {
            return Ok(None);
        };
        let previous = row.previous.as_ref().ok_or_else(invalid_plan)?;
        let reviewed = &self.accepted.reviewed;
        let mut file = reviewed
            .old
            .files
            .get(previous)
            .cloned()
            .ok_or_else(invalid_plan)?;
        let target = reviewed.next.files.get(target).ok_or_else(invalid_plan)?;
        file.option.clone_from(&target.option);
        Ok(Some((previous, file)))
    }

    fn keep_missing(
        &self,
        row: &'a UpgradeRow,
    ) -> Result<(&'a PackPath, LockedFile), ModpackInstallError> {
        let path = row.next.as_ref().ok_or_else(invalid_plan)?;
        let reviewed = &self.accepted.reviewed;
        let mut file = reviewed
            .next
            .files
            .get(path)
            .cloned()
            .ok_or_else(invalid_plan)?;
        if file.sha1.is_empty() {
            let previous = row
                .previous
                .as_ref()
                .and_then(|path| reviewed.old.files.get(path))
                .ok_or_else(invalid_plan)?;
            // An unfetched MD5-only release has no SHA-1 to replace the last verified digest.
            file.sha1.clone_from(&previous.sha1);
        }
        Ok((path, file))
    }

    fn unchanged(&self, path: &'a PackPath) -> Option<(&'a PackPath, &'a LockedFile)> {
        let reviewed = &self.accepted.reviewed;
        let lock = if path.is_preserved() {
            &reviewed.old
        } else {
            &reviewed.next
        };
        Some((path, lock.files.get(path)?))
    }

    fn install(
        &self,
        row: &'a UpgradeRow,
        before: Option<(&PackPath, bool)>,
    ) -> Result<(&'a PackPath, &'a LockedFile), ModpackInstallError> {
        let path = row.next.as_ref().ok_or_else(invalid_plan)?;
        let (verified, packaged_disabled) = self.files.get(path).ok_or_else(invalid_plan)?;
        let locked = self.staged_lock.files.get(path).ok_or_else(invalid_plan)?;
        let target = actual_path(
            path,
            before.map_or(*packaged_disabled, |(_, disabled)| disabled),
        )?;
        self.accepted
            .reviewed
            .disk
            .clear_directory(self.staged, path, &target)?;
        match (&row.action, before) {
            (FileAction::BackupUserThenInstall, Some((previous, disabled))) => {
                let previous = editable(previous, disabled)?;
                self.staged.backup(previous.as_str(), self.release)?;
                self.staged.install(target.as_str(), verified)?;
            }
            (_, Some((previous, disabled))) => {
                let previous = editable(previous, disabled)?;
                editable(path, false)?;
                self.replace(&previous, &target, verified)?;
            }
            (_, None) => self.staged.install(target.as_str(), verified)?,
        }
        Ok((path, locked))
    }

    fn replace(&self, previous: &PackPath, target: &PackPath, verified: &Path) -> io::Result<()> {
        if previous == target {
            return self
                .staged
                .replace(previous.as_str(), target.as_str(), verified);
        }
        // The staged copy is disposable. Vacate an alias before writing its new name.
        self.staged.remove(previous.as_str())?;
        self.staged.install(target.as_str(), verified)
    }
}

fn editable(path: &PackPath, disabled: bool) -> Result<PackPath, ModpackInstallError> {
    if path.is_preserved() {
        return Err(message("Pack upgrades preserve player data."));
    }
    actual_path(path, disabled)
}

fn invalid_plan() -> ModpackInstallError {
    message("A reviewed modpack file is missing from staging.")
}

pub(super) fn drift(error: io::Error) -> ModpackInstallError {
    if error.kind() == io::ErrorKind::WouldBlock {
        ModpackInstallError::UpgradeDrift
    } else {
        error.into()
    }
}
