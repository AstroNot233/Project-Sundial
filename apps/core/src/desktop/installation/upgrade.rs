// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop workflow for safely upgrading a complete instance.

use std::{path::PathBuf, time::Instant};

use axlauncher_domain::{is_version_id, is_visible_instance_name};
use axlauncher_instance_content::operations::override_upgrade_blocker;
use axlauncher_state::profile::{Game, InstanceUpgradeSnapshot, Profile, StagedProfile};
use axlauncher_storage::{DataDir, DataPath};
use uuid::Uuid;

use crate::desktop::{
    content::{
        ContentInstance, DesktopContent, InstanceUpgradeMod, instance_upgrade::verify_upgrade_mods,
        transfers::apply_upgrade_mods,
    },
    events::DesktopEvents,
    instances::{DesktopInstances, InstanceChange, InstanceCreation},
    on_worker,
    sources::DownloadOptions,
};

use super::{InstallRequest, InstallTarget};

/// The preview owns the target and selections that will be applied.
#[derive(Clone)]
pub struct InstanceUpgradePlan {
    source: ContentInstance,
    expected: Profile,
    target: Game,
    mods: Vec<InstanceUpgradeMod>,
    catalog_incomplete: bool,
}

impl InstanceUpgradePlan {
    pub fn mods(&self) -> &[InstanceUpgradeMod] {
        &self.mods
    }

    pub fn catalog_incomplete(&self) -> bool {
        self.catalog_incomplete
    }

    /// Recalculates the cached dependency decisions after an explicit override.
    pub fn set_keep_unverified(&mut self, path: &str, keep: bool) {
        let started = Instant::now();
        if override_upgrade_blocker(&mut self.mods, path, keep) {
            tracing::debug!(
                mods = self.mods.len(),
                duration_ms = started.elapsed().as_secs_f64() * 1000.0,
                "upgrade blockers recomputed"
            );
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceUpgradeProgress {
    Copying,
    PreparingMods,
    InstallingGame,
    Publishing,
}

pub enum InstanceUpgradeMode {
    Copy,
    InPlace { backup_name: String },
}

/// Binds the instance upgrade to the profile root and its desktop event scope.
#[derive(Clone)]
pub struct DesktopInstanceUpgrade {
    data: DataDir,
    events: DesktopEvents,
}

impl DesktopInstanceUpgrade {
    pub fn new(data: DataDir, events: &DesktopEvents) -> Self {
        Self {
            data,
            events: events.clone(),
        }
    }

    /// Looks up mod compatibility without modifying the instance files.
    pub fn preview_upgrade(
        &self,
        source: ContentInstance,
        target: Game,
    ) -> Result<InstanceUpgradePlan, String> {
        let started = Instant::now();
        let content = DesktopContent::new(self.data.clone(), &self.events);
        let _hold = content.hold_upgrade_source(&source).map_err(message)?;
        let expected = content.upgrade_source_profile(&source).map_err(message)?;
        validate_target(&expected, &target)?;
        let (mods, catalog_incomplete) = on_worker(content.plan_upgrade_mods(&source, &target))
            .map_err(message)?
            .map_err(message)?;
        tracing::info!(
            mods = mods.len(),
            duration_ms = started.elapsed().as_secs_f64() * 1000.0,
            "instance upgrade preview prepared"
        );
        Ok(InstanceUpgradePlan {
            source,
            expected,
            target,
            mods,
            catalog_incomplete,
        })
    }

    /// Publishes the prepared upgrade only after its files and shared game are ready.
    pub fn upgrade(
        &self,
        plan: &InstanceUpgradePlan,
        name: String,
        mode: InstanceUpgradeMode,
        downloads: DownloadOptions,
        mut progress: impl FnMut(InstanceUpgradeProgress),
    ) -> Result<PathBuf, String> {
        if !is_visible_instance_name(&name) {
            return Err("Enter an instance name.".into());
        }
        progress(InstanceUpgradeProgress::Copying);
        let (staged, profile, snapshot) = self.stage_upgrade(plan, name)?;
        progress(InstanceUpgradeProgress::PreparingMods);
        on_worker(apply_upgrade_mods(&self.data, &staged, &plan.mods)).map_err(message)??;
        progress(InstanceUpgradeProgress::InstallingGame);
        let target = validate_target(&plan.expected, &plan.target)?;
        let instance =
            matches!(&mode, InstanceUpgradeMode::InPlace { .. }).then_some(plan.expected.id());
        let version = InstallRequest::new(&self.data, target, downloads, &self.events)
            .map_err(message)?
            .with_profile(instance)
            .prepare(|_| {})?;
        progress(InstanceUpgradeProgress::Publishing);
        match mode {
            InstanceUpgradeMode::Copy => self.publish_upgrade_copy(staged, profile, &version),
            InstanceUpgradeMode::InPlace { backup_name } => self.publish_upgrade_in_place(
                plan,
                staged,
                profile,
                snapshot,
                &version,
                backup_name,
            ),
        }
    }

    fn stage_upgrade(
        &self,
        plan: &InstanceUpgradePlan,
        name: String,
    ) -> Result<(StagedProfile, Profile, InstanceUpgradeSnapshot), String> {
        let content = DesktopContent::new(self.data.clone(), &self.events);
        let _hold = content.hold_upgrade_source(&plan.source).map_err(message)?;
        let staged = StagedProfile::new(self.data.path(DataPath::Profiles)).map_err(message)?;
        let (profile, snapshot) = staged
            .copy_for_upgrade(
                &self.data,
                plan.source.directory(),
                &plan.expected,
                name,
                plan.target.clone(),
            )
            .map_err(message)?;
        verify_upgrade_mods(&staged, &plan.mods).map_err(message)?;
        Ok((staged, profile, snapshot))
    }

    fn publish_upgrade_copy(
        &self,
        staged: StagedProfile,
        profile: Profile,
        version_id: &str,
    ) -> Result<PathBuf, String> {
        let id = Uuid::try_parse(profile.id()).map_err(message)?;
        let instances = DesktopInstances::new(self.data.clone(), &self.events);
        let slot = instances.reserve_profile_change().map_err(message)?;
        let mut commits = instances.order_commits();
        let path = staged
            .publish_installed(profile, version_id)
            .map_err(message)?;
        commits.publish(
            slot,
            Some(id),
            InstanceChange::Created(InstanceCreation::Upgrade),
        );
        Ok(path)
    }

    fn publish_upgrade_in_place(
        &self,
        plan: &InstanceUpgradePlan,
        staged: StagedProfile,
        profile: Profile,
        snapshot: InstanceUpgradeSnapshot,
        version: &str,
        backup_name: String,
    ) -> Result<PathBuf, String> {
        let content = DesktopContent::new(self.data.clone(), &self.events);
        let hold = content.hold_upgrade_source(&plan.source).map_err(message)?;
        let instances = DesktopInstances::new(self.data.clone(), &self.events);
        let slot = instances.reserve_change().map_err(message)?;
        let mut commits = instances.order_commits();
        let id = Uuid::try_parse(plan.expected.id()).map_err(message)?;
        staged
            .publish_upgrade_in_place(snapshot, profile, version, backup_name)
            .map_err(message)?;
        drop(hold);
        commits.publish(slot, Some(id), InstanceChange::Upgraded);
        Ok(plan.source.directory().to_path_buf())
    }
}

fn validate_target(profile: &Profile, game: &Game) -> Result<InstallTarget, String> {
    let source = profile
        .game()
        .ok_or_else(|| "The instance has no Minecraft version.".to_owned())?;
    if source.is_runtime_isolated() {
        return Err("Instances with an isolated game runtime cannot be upgraded yet.".into());
    }
    if !is_version_id(&game.minecraft) {
        return Err("Choose a valid Minecraft version.".into());
    }
    let target = InstallTarget::for_game(game)
        .ok_or_else(|| "The target loader is not supported.".to_owned())?;
    if InstallTarget::for_game(source).is_some_and(|source| source.key() == target.key()) {
        return Err("Choose a different Minecraft version or loader build.".into());
    }
    Ok(target)
}

fn message(error: impl ToString) -> String {
    error.to_string()
}
