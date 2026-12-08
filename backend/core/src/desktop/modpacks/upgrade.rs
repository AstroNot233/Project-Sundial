// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::pack::{PackLink, PackLock};
use axlauncher_modpack::{InstallPlan, upgrade::UpgradePlan};
use axlauncher_scheduler_backend::{CommandContext, SchedulerError};
use axlauncher_state::profile::{self, Game, Profile};

use super::{ModpackInstallError, ModpackProgressEvent, blocking, options::AwaitingOptions};
use crate::desktop::{
    content::{ContentClient, ContentInstance, DesktopContent},
    data::DataRoot,
};

mod review;
mod snapshot;
mod write;
pub use review::{
    PackGameChange, PackReviewGroup, PackReviewRow, PackUpgradeReview, ReviewDecision,
};
use snapshot::Snapshot;

pub(super) use write::{PublicationInput, publish};

pub(super) struct UpgradeTarget {
    pub(super) source: ContentInstance,
    pub(super) installed: PackLink,
}

pub(super) struct AwaitingReview {
    pub(super) waiting: AwaitingOptions,
    pub(super) plan: InstallPlan,
    pub(super) approved: ReviewedUpgrade,
    pub(super) review: PackUpgradeReview,
}

pub(super) struct ReviewedUpgrade {
    target: UpgradeTarget,
    profile: Profile,
    old: PackLock,
    next: PackLock,
    disk: Snapshot,
    diff: UpgradePlan,
    incompatible: Vec<String>,
}

pub(super) struct AcceptedUpgrade {
    pub(super) reviewed: ReviewedUpgrade,
    pub(super) decision: ReviewDecision,
}

impl AwaitingReview {
    pub(super) fn edit_options(mut self) -> AwaitingOptions {
        self.waiting.upgrade = Some(self.approved.target);
        self.waiting
    }

    pub(super) async fn accept(
        mut self,
        decision: ReviewDecision,
        folder: axlauncher_state::profile::ProfileFolderName,
    ) -> Result<super::install::PendingInstall, ModpackInstallError> {
        let resolutions = decision.resolutions();
        let required = self.approved.diff.required_files(&resolutions);
        self.plan.retain(|path| {
            super::lock::enabled_path(path).is_ok_and(|path| required.contains(&path))
        });
        self.waiting.owner.resume();
        let mut pending = super::install::PendingInstall::new_upgrade(
            self.waiting.data,
            folder,
            self.plan,
            self.waiting.owner,
            AcceptedUpgrade {
                reviewed: self.approved,
                decision,
            },
        )
        .await?;
        pending.set_catalog(self.waiting.catalog);
        Ok(pending)
    }
}

pub(super) fn linked_profile(profile: &Profile) -> Result<&PackLink, String> {
    if profile.game().is_none_or(Game::is_runtime_isolated) {
        return Err("Only workspace instances with a shared runtime can update a modpack.".into());
    }
    profile
        .pack()
        .ok_or_else(|| "The instance is no longer linked to a modpack.".into())
}

pub(super) fn game_for(plan: &InstallPlan) -> Game {
    let game = Game::new(plan.game().minecraft());
    match plan.game().loader() {
        Some((kind, version)) => game.with_loader(kind.as_str(), Some(version.to_owned())),
        None => game,
    }
}

pub(super) async fn prepare_review(
    waiting: AwaitingOptions,
    plan: InstallPlan,
    target: UpgradeTarget,
    content: &ContentClient,
    context: &CommandContext<ModpackProgressEvent>,
) -> Result<AwaitingReview, ModpackInstallError> {
    let data = waiting.data.clone();
    let content = content.bind(DataRoot(data.clone()));
    let signal = waiting.owner.cancellation();
    let command = context.cancellation().clone();
    let canceled = signal.clone();
    let (plan, work) = blocking(move || {
        let stopped = || command.is_cancelled() || canceled.is_cancelled();
        let result = review_target(&content, &data, target, &plan, stopped);
        (plan, result)
    })
    .await?;
    if context.cancellation().is_cancelled() || signal.is_cancelled() {
        return Err(SchedulerError::Cancelled.into());
    }
    let (approved, game_change) = work?;
    let review = review::build(
        &approved,
        &waiting.catalog.link,
        &waiting.options,
        game_change,
    );
    Ok(AwaitingReview {
        waiting,
        plan,
        approved,
        review,
    })
}

fn review_target(
    content: &DesktopContent,
    data: &axlauncher_storage::DataDir,
    target: UpgradeTarget,
    plan: &InstallPlan,
    stopped: impl Fn() -> bool,
) -> Result<(ReviewedUpgrade, Option<PackGameChange>), ModpackInstallError> {
    let next = super::lock::candidate_lock(plan, &stopped).map_err(message)?;
    let _hold = content
        .hold_upgrade_source(&target.source)
        .map_err(message)?;
    let profile = content
        .upgrade_source_profile(&target.source)
        .map_err(source_error)?;
    if profile.pack() != Some(&target.installed) {
        return Err(ModpackInstallError::UpgradeDrift);
    }
    linked_profile(&profile).map_err(message)?;
    let directory = target.source.directory();
    let old = profile::read_pack_lock(directory)
        .map_err(message)?
        .ok_or(ModpackInstallError::UpgradeDrift)?;
    let game = game_for(plan);
    let game_change = review::game_change(&profile, &game);
    let mods = if game_change.is_some() {
        crate::desktop::on_worker(content.plan_upgrade_mods(&target.source, &game))
            .map_err(message)?
            .map_err(message)?
            .0
    } else {
        Vec::new()
    };
    let (disk, projects) =
        Snapshot::capture(directory, data, &old, &next, game_change.is_some(), stopped)?;
    let diff = axlauncher_modpack::upgrade::plan_upgrade(&old, &next, disk.files(), &projects);
    let incompatible = disk.incompatible(&old, &diff, &mods)?;
    Ok((
        ReviewedUpgrade {
            target,
            profile,
            old,
            next,
            disk,
            diff,
            incompatible,
        },
        game_change,
    ))
}

fn source_error(error: crate::desktop::content::ContentError) -> ModpackInstallError {
    match error {
        crate::desktop::content::ContentError::InstanceChanged => ModpackInstallError::UpgradeDrift,
        error => message(error),
    }
}

fn message(error: impl ToString) -> ModpackInstallError {
    ModpackInstallError::Preparation(error.to_string())
}
