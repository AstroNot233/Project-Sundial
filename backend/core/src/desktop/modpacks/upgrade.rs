// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::pack::{PackLink, PackLock};
use axlauncher_minecraft_instances::NativePackSource;
use axlauncher_modpack::{InstallPlan, upgrade::UpgradePlan};
use axlauncher_scheduler_backend::{CommandContext, SchedulerError};
use axlauncher_state::{
    MinecraftRoot,
    profile::{self, Game, Profile},
};

use super::{
    ModpackInstallError, ModpackProgressEvent, PackGameChange, PackUpgradeReview, ReviewDecision,
    blocking, options::AwaitingOptions, request::UpgradeTarget,
};
use crate::desktop::{
    content::{ContentClient, ContentInstance, DesktopContent},
    data::DataRoot,
};

mod native;
mod review;
mod snapshot;
mod write;
use snapshot::Snapshot;

pub(super) use write::PublicationInput;

pub(super) fn publish(
    input: PublicationInput<'_>,
    accepted: &AcceptedUpgrade,
) -> Result<super::ModpackTerminalOutcome, ModpackInstallError> {
    match &accepted.reviewed.source {
        ReviewedSource::Workspace(profile) => write::publish_workspace(input, accepted, profile),
        ReviewedSource::Native { root, record } => native::publish(input, accepted, root, record),
    }
}

pub(super) struct AwaitingReview {
    waiting: AwaitingOptions,
    pub(super) plan: InstallPlan,
    pub(super) approved: ReviewedUpgrade,
    pub(super) review: PackUpgradeReview,
}

pub(super) struct ReviewedUpgrade {
    target: UpgradeTarget,
    source: ReviewedSource,
    old: PackLock,
    next: PackLock,
    disk: Snapshot,
    diff: UpgradePlan,
    incompatible: Vec<String>,
}

enum ReviewedSource {
    Workspace(Box<Profile>),
    Native {
        root: MinecraftRoot,
        record: Box<NativePackSource>,
    },
}

impl ReviewedSource {
    fn capture(
        content: &DesktopContent,
        data: &axlauncher_storage::DataDir,
        source: &ContentInstance,
    ) -> Result<Self, ModpackInstallError> {
        if let Some((root, record)) = source.native_pack_source(data).map_err(source_error)? {
            return Ok(Self::Native {
                root,
                record: Box::new(record),
            });
        }
        let profile = content
            .upgrade_source_profile(source)
            .map_err(source_error)?;
        Ok(Self::Workspace(Box::new(profile)))
    }

    fn link(&self) -> Result<&PackLink, String> {
        match self {
            Self::Workspace(profile) => linked_profile(profile),
            Self::Native { record, .. } => record
                .link()
                .ok_or_else(|| "The Minecraft version is no longer linked to a modpack.".into()),
        }
    }

    fn game(&self) -> Option<Game> {
        match self {
            Self::Workspace(profile) => profile.map_game(Clone::clone),
            Self::Native { record, .. } => {
                let game = record.game();
                let base = Game::new(game.minecraft()?);
                Some(match game.loader() {
                    Some(loader) => base.with_loader(
                        crate::desktop::instance_model::loader_kind(loader.kind).as_str(),
                        Some(loader.build.clone()),
                    ),
                    None => base,
                })
            }
        }
    }

    fn lock(&self, directory: &std::path::Path) -> Result<PackLock, ModpackInstallError> {
        match self {
            Self::Workspace(_) => profile::read_pack_lock(directory)
                .map_err(message)?
                .ok_or(ModpackInstallError::UpgradeDrift),
            Self::Native { record, .. } => Ok(record.lock().clone()),
        }
    }
}

pub(super) fn live_link(
    content: &DesktopContent,
    data: &axlauncher_storage::DataDir,
    source: &ContentInstance,
) -> Result<PackLink, ModpackInstallError> {
    ReviewedSource::capture(content, data, source)?
        .link()
        .cloned()
        .map_err(message)
}

fn installed_lock(
    content: &DesktopContent,
    data: &axlauncher_storage::DataDir,
    target: &UpgradeTarget,
) -> Result<PackLock, ModpackInstallError> {
    let _hold = content
        .hold_upgrade_source(&target.source)
        .map_err(message)?;
    let source = ReviewedSource::capture(content, data, &target.source)?;
    if source.link().map_err(message)? != &target.installed {
        return Err(ModpackInstallError::UpgradeDrift);
    }
    source.lock(target.source.directory())
}

async fn installed_origins(
    data: &axlauncher_storage::DataDir,
    content: &DesktopContent,
    target: &UpgradeTarget,
    plan: &InstallPlan,
    stop: &axlauncher_worker::Cancellation,
) -> Result<super::identify::files::Origins, ModpackInstallError> {
    if !plan.downloads().iter().any(|file| {
        file.origin().is_some_and(|(project, _)| {
            project.platform() == Some(axlauncher_domain::content::Platform::Modrinth)
        })
    }) {
        return Ok(super::identify::files::Origins::new());
    }
    let old = with_installed_lock(data, content, target).await?;
    let hashes = old
        .files
        .iter()
        .filter(|(path, file)| file.origin.is_none() && path.as_str().starts_with("mods/"))
        .map(|(_, file)| file.sha1.as_str());
    super::identify::files::resolve(data, hashes, stop).await
}

pub(super) async fn with_installed_lock(
    data: &axlauncher_storage::DataDir,
    content: &DesktopContent,
    target: &UpgradeTarget,
) -> Result<PackLock, ModpackInstallError> {
    let (data, content, target) = (data.clone(), content.clone(), target.clone());
    super::blocking(move || installed_lock(&content, &data, &target)).await?
}

pub(super) struct AcceptedUpgrade {
    pub(super) reviewed: ReviewedUpgrade,
    pub(super) decision: ReviewDecision,
}

impl AcceptedUpgrade {
    pub(super) fn native(&self) -> Option<(MinecraftRoot, String)> {
        let ReviewedSource::Native { root, .. } = &self.reviewed.source else {
            return None;
        };
        let folder = self
            .reviewed
            .target
            .source
            .directory()
            .file_name()?
            .to_str()?;
        Some((root.clone(), folder.to_owned()))
    }
}

impl AwaitingReview {
    pub(super) fn task_id(&self) -> crate::desktop::downloads::TaskId {
        self.waiting.owner.id()
    }

    pub(super) fn cancellation(&self) -> axlauncher_worker::Cancellation {
        self.waiting.owner.cancellation()
    }

    pub(super) fn wait_for_review(self) -> Option<Self> {
        use crate::desktop::downloads::{NeedsAction, TaskOutcome};
        if self.waiting.owner.needs_action(NeedsAction::Review) {
            return Some(self);
        }
        self.waiting.owner.finish(TaskOutcome::Cancelled);
        None
    }

    pub(super) fn is_native(&self) -> bool {
        self.approved.target.is_native()
    }

    pub(super) fn edit_options(mut self) -> AwaitingOptions {
        self.waiting.upgrade = Some(self.approved.target);
        self.waiting
    }

    pub(super) fn approve(
        mut self,
        decision: ReviewDecision,
    ) -> (AwaitingOptions, InstallPlan, AcceptedUpgrade) {
        let resolutions = decision.resolutions();
        let required = self.approved.diff.required_files(&resolutions);
        self.plan.retain(|path| {
            super::lock::enabled_path(path).is_ok_and(|path| required.contains(&path))
        });
        self.waiting.owner.resume();
        (
            self.waiting,
            self.plan,
            AcceptedUpgrade {
                reviewed: self.approved,
                decision,
            },
        )
    }
}

pub(super) fn linked_profile(profile: &Profile) -> Result<&PackLink, String> {
    profile.link_for_shared_runtime().map_err(str::to_owned)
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
    let origins = installed_origins(&data, &content, &target, &plan, &signal).await?;
    let (plan, work) = blocking(move || {
        let stopped = || command.is_cancelled() || canceled.is_cancelled();
        let result = review_target(
            &content,
            &data,
            target,
            &plan,
            &origins,
            (&canceled, stopped),
        );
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
    origins: &super::identify::files::Origins,
    (cancel, stopped): (&axlauncher_worker::Cancellation, impl Fn() -> bool),
) -> Result<(ReviewedUpgrade, Option<PackGameChange>), ModpackInstallError> {
    let next = super::lock::candidate_lock(plan, &stopped).map_err(message)?;
    let _hold = content
        .hold_upgrade_source(&target.source)
        .map_err(message)?;
    let source = ReviewedSource::capture(content, data, &target.source)?;
    if source.link().map_err(message)? != &target.installed {
        return Err(ModpackInstallError::UpgradeDrift);
    }
    let directory = target.source.directory();
    let old = source.lock(directory)?;
    if old
        .files
        .keys()
        .chain(next.files.keys())
        .any(|path| !target.source.accepts_pack_path(path.as_str()))
    {
        return Err(message(
            "The pack contains a reserved Minecraft version path.",
        ));
    }
    let game = game_for(plan);
    let previous = source
        .game()
        .ok_or_else(|| message("The installed Minecraft version could not be identified."))?;
    let game_change = super::types::review::game_change(&previous, &game);
    let mods = if game_change.is_some() {
        crate::desktop::on_current_runtime(content.plan_upgrade_mods(&target.source, &game))
            .map_err(message)?
            .map_err(message)?
            .0
    } else {
        Vec::new()
    };
    let (disk, projects) = Snapshot::capture(
        directory,
        data,
        &old,
        &next,
        game_change.is_some(),
        cancel,
        stopped,
    )?;
    let mut identified = old.clone();
    super::identify::files::fill_missing(&mut identified, origins);
    let diff = disk.compare(&identified, &next, &projects)?;
    let incompatible = disk.incompatible(&diff, &mods)?;
    Ok((
        ReviewedUpgrade {
            target,
            source,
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
        crate::desktop::content::ContentError::Io(error)
            if error.kind() == std::io::ErrorKind::WouldBlock =>
        {
            ModpackInstallError::UpgradeDrift
        }
        error => message(error),
    }
}

fn message(error: impl ToString) -> ModpackInstallError {
    ModpackInstallError::Preparation(error.to_string())
}
