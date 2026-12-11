// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop workflow for safely upgrading a complete instance.

use std::{path::PathBuf, time::Instant};

use axlauncher_domain::{is_version_id, is_visible_instance_name};
use axlauncher_instance_content::operations::override_upgrade_blocker;
use axlauncher_state::profile::{Game, InstanceUpgradeSnapshot, Profile, StagedProfile};
use axlauncher_storage::{DataDir, DataPath};

use crate::desktop::{
    content::{
        ContentClient, ContentInstance, DesktopContent, InstanceUpgradeMod,
        instance_upgrade::verify_upgrade_mods, transfers::apply_upgrade_mods,
    },
    data::{DataRoot, GameSelection},
    downloads::{DownloadTaskKind, StageKind, TaskOutcome, TaskStages},
    events::DesktopEvents,
    instance_model::{Instance, InstanceId},
    instances::{CommitSelection, DesktopInstances, InstanceChange, InstanceCreation},
    settings::DownloadOptions,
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
    content: DesktopContent,
}

impl DesktopInstanceUpgrade {
    pub fn new(data: DataRoot, events: &DesktopEvents) -> Self {
        let content = ContentClient::new(events).bind(data.clone());
        Self {
            data: data.0,
            events: events.clone(),
            content,
        }
    }

    /// Only workspace instances with a shared game runtime support upgrades.
    pub fn source_game(instance: &Instance) -> Option<GameSelection> {
        let game = instance.profile()?.map_game(|game| game)?;
        (!game.is_runtime_isolated()).then(|| game.clone().into())
    }

    /// Looks up mod compatibility without modifying the instance files.
    pub fn preview_upgrade(
        &self,
        source: ContentInstance,
        target: GameSelection,
    ) -> Result<InstanceUpgradePlan, String> {
        let target = target.0;
        let started = Instant::now();
        let content = &self.content;
        let _hold = content.hold_upgrade_source(&source).map_err(message)?;
        let expected = content.upgrade_source_profile(&source).map_err(message)?;
        if expected.is_linked() {
            return Err("Unlink the modpack before changing the Minecraft version.".into());
        }
        validate_target(&expected, &target)?;
        let (mods, catalog_incomplete) = self
            .events
            .runtime()
            .block_on(content.plan_upgrade_mods(&source, &target))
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
        progress: impl FnMut(InstanceUpgradeProgress),
    ) -> Result<PathBuf, String> {
        if !is_visible_instance_name(&name) {
            return Err("Enter an instance name.".into());
        }
        let mut planned = vec![StageKind::ContentFiles];
        planned.extend(super::GAME_STAGES);
        planned.push(StageKind::Publish);
        let owner = self
            .events
            .begin_download(DownloadTaskKind::ContentUpgrade, &name, &planned)
            .map_err(message)?;
        let stages = owner.stages();
        let result = self.run_upgrade(plan, name, mode, downloads, &stages, progress);
        owner.finish(match &result {
            Ok(_) => TaskOutcome::Completed,
            Err(_) if stages.cancellation().is_cancelled() => TaskOutcome::Cancelled,
            Err(_) => TaskOutcome::Failed,
        });
        result
    }

    fn run_upgrade(
        &self,
        plan: &InstanceUpgradePlan,
        name: String,
        mode: InstanceUpgradeMode,
        downloads: DownloadOptions,
        stages: &TaskStages,
        mut progress: impl FnMut(InstanceUpgradeProgress),
    ) -> Result<PathBuf, String> {
        let _workspace = super::lock_active_workspace(&self.data)?;
        progress(InstanceUpgradeProgress::Copying);
        let (staged, profile, snapshot) = self.stage_upgrade(plan, name)?;
        progress(InstanceUpgradeProgress::PreparingMods);
        self.events
            .runtime()
            .block_on(apply_upgrade_mods(&self.data, &staged, &plan.mods, stages))
            .map_err(message)?;
        progress(InstanceUpgradeProgress::InstallingGame);
        let target = validate_target(&plan.expected, &plan.target)?;
        let instance = matches!(&mode, InstanceUpgradeMode::InPlace { .. })
            .then(|| InstanceId::from_profile(plan.expected.id()))
            .flatten();
        let version = InstallRequest::new(&self.data, target, downloads, &self.events)
            .map_err(message)?
            .with_instance(instance)
            .with_task(stages.clone())
            .prepare(|_| {})?;
        if !stages.begin_commit() {
            return Err("Upgrade cancelled.".into());
        }
        let publish = stages.stage(StageKind::Publish);
        publish.start();
        progress(InstanceUpgradeProgress::Publishing);
        let result = match mode {
            InstanceUpgradeMode::Copy => self.publish_upgrade_copy(staged, profile, &version),
            InstanceUpgradeMode::InPlace { backup_name } => self.publish_upgrade_in_place(
                plan,
                staged,
                profile,
                snapshot,
                &version,
                backup_name,
            ),
        };
        publish.settle(result.is_ok());
        result
    }

    fn stage_upgrade(
        &self,
        plan: &InstanceUpgradePlan,
        name: String,
    ) -> Result<(StagedProfile, Profile, InstanceUpgradeSnapshot), String> {
        let content = &self.content;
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
        let id = InstanceId::from_profile(profile.id()).ok_or("Invalid profile identity.")?;
        let instances = DesktopInstances::new(self.data.clone(), &self.events);
        let commits = instances
            .begin_change(CommitSelection::MayChange)
            .map_err(message)?;
        let path = staged
            .publish_installed(profile, version_id, None)
            .map_err(message)?;
        commits.publish(Some(id), InstanceChange::Created(InstanceCreation::Upgrade));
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
        let content = &self.content;
        let hold = content.hold_upgrade_source(&plan.source).map_err(message)?;
        let instances = DesktopInstances::new(self.data.clone(), &self.events);
        let commits = instances
            .begin_change(CommitSelection::Preserve)
            .map_err(message)?;
        let id = InstanceId::from_profile(plan.expected.id()).ok_or("Invalid profile identity.")?;
        staged
            .publish_upgrade_in_place(snapshot, profile, version, backup_name)
            .map_err(message)?;
        drop(hold);
        commits.publish(Some(id), InstanceChange::Upgraded);
        Ok(plan.source.directory().to_path_buf())
    }
}

fn validate_target(profile: &Profile, game: &Game) -> Result<InstallTarget, String> {
    let source = profile
        .map_game(|game| game)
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
