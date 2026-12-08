use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU16;
use std::path::PathBuf;

use axlauncher_event::{EventCategory, EventEnvelope, EventMetadata, EventPayload, LifecyclePhase};
use axlauncher_modpack::PlanOptions;
use axlauncher_scheduler_backend::{
    Command, CommandContext, Handler, HandlerOutcome, SchedulerError,
};
use axlauncher_state::MinecraftRoot;
use axlauncher_state::profile::ProfileFolderName;
use axlauncher_storage::DataDir;

use super::archive;
use super::catalog::{self, CatalogPack};
use super::install::{PendingInstall, PreparedInstall, begin_task};
use super::options::{AwaitingOptions, CatalogInstall, option_labels};
use super::request::{ModpackRequest, ResumeChoice, Source};
use super::suspended::{Suspended, SuspendedAttempt};
use super::{ModpackInstallError, ModpackInstallResult, ModpackProgressEvent, ModpackResume};
use crate::desktop::downloads::{DownloadCenter, StageKind, TaskOwner};
use crate::desktop::settings::DownloadOptions;

pub(super) enum Prepared {
    Install(Box<PreparedInstall>),
    Options(Box<AwaitingOptions>),
}

struct InstallPreparation {
    folder: ProfileFolderName,
    options: DownloadOptions,
    local: BTreeMap<String, PathBuf>,
    metadata: EventMetadata,
    context: CommandContext<ModpackProgressEvent>,
    run_game: super::install::game::PrepareGame,
}

impl InstallPreparation {
    async fn finish(self, pending: PendingInstall) -> Result<Prepared, ModpackInstallError> {
        pending
            .prepare(
                self.folder,
                self.options,
                self.local,
                self.metadata,
                self.context,
                self.run_game,
            )
            .await
            .map(|install| Prepared::Install(Box::new(install)))
    }

    async fn choose(
        self,
        mut waiting: AwaitingOptions,
        selected: Option<BTreeSet<String>>,
    ) -> Result<Prepared, ModpackInstallError> {
        if selected.is_none() && !waiting.catalog.archive.pack().optional_files().is_empty() {
            waiting.options = awaiting_labels(&waiting, &self.context).await?;
            return Ok(Prepared::Options(Box::new(waiting)));
        }
        let pending = waiting
            .plan(
                self.folder.clone(),
                selected.unwrap_or_default(),
                &self.context,
            )
            .await?;
        self.finish(pending).await
    }
}

pub(super) struct ModpackCommand(pub(super) ModpackRequest);

impl EventPayload for ModpackCommand {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

impl Command for ModpackCommand {
    type Progress = ModpackProgressEvent;
    type Prepared = Prepared;
    type Output = ModpackInstallResult;
    type Error = ModpackInstallError;
}

#[derive(Clone)]
pub(super) struct ModpackHandler {
    suspended: Suspended,
    downloads: DownloadCenter,
    #[cfg(test)]
    pub(super) prepare_game: super::install::game::PrepareGame,
}

impl ModpackHandler {
    pub(super) fn new(suspended: Suspended, downloads: DownloadCenter) -> Self {
        Self {
            suspended,
            downloads,
            #[cfg(test)]
            prepare_game: super::install::game::prepare_game,
        }
    }

    fn game_preparer(&self) -> super::install::game::PrepareGame {
        #[cfg(test)]
        return self.prepare_game;
        #[cfg(not(test))]
        super::install::game::prepare_game
    }

    async fn prepare(
        self,
        request: ModpackRequest,
        metadata: EventMetadata,
        context: CommandContext<ModpackProgressEvent>,
    ) -> Result<Prepared, ModpackInstallError> {
        let ModpackRequest {
            source,
            folder,
            options,
            local,
        } = request;
        let name = ProfileFolderName::new(&folder)?;
        let preparation = InstallPreparation {
            folder: name.clone(),
            options,
            local,
            metadata,
            context,
            run_game: self.game_preparer(),
        };
        let context = &preparation.context;
        let pending = match source {
            Source::New {
                data,
                pack,
                selected,
                automatic,
                minecraft,
            } => {
                let owner = begin_task(&self.downloads, &folder)?;
                prepare_local(
                    data,
                    name.clone(),
                    minecraft.map(|root| (root, folder)),
                    owner,
                    (pack, selected, automatic),
                    context,
                )
                .await?
            }
            Source::Catalog {
                data,
                pack,
                automatic,
                minecraft,
            } => {
                let owner = begin_task(&self.downloads, &folder)?;
                let waiting = fetch_catalog(
                    data,
                    &pack,
                    automatic,
                    minecraft.map(|root| (root, folder)),
                    owner,
                    context,
                )
                .await?;
                return preparation.choose(waiting, pack.preselected).await;
            }
            Source::Resume { resume, choice } => {
                self.resume(&resume, choice, name, context).await?
            }
        };
        preparation.finish(pending).await
    }

    async fn resume(
        &self,
        resume: &ModpackResume,
        choice: ResumeChoice,
        folder: ProfileFolderName,
        context: &CommandContext<ModpackProgressEvent>,
    ) -> Result<PendingInstall, ModpackInstallError> {
        let options = matches!(choice, ResumeChoice::Options(_));
        match (self.suspended.take(resume, options), choice) {
            (Some(SuspendedAttempt::Files(mut pending)), ResumeChoice::Files { skip_manual }) => {
                pending.resume(skip_manual);
                Ok(*pending)
            }
            (Some(SuspendedAttempt::Options(waiting)), ResumeChoice::Options(selected)) => {
                waiting.plan(folder, selected, context).await
            }
            _ => Err(ModpackInstallError::ResumeUnavailable),
        }
    }
}

async fn prepare_local(
    data: DataDir,
    folder: ProfileFolderName,
    destination: Option<(MinecraftRoot, String)>,
    owner: TaskOwner,
    (pack, selected, automatic): (super::ModpackInspectView, BTreeSet<String>, bool),
    context: &CommandContext<ModpackProgressEvent>,
) -> Result<PendingInstall, ModpackInstallError> {
    let choices = pack.selected_options(&selected)?;
    let archive = pack.local.clone();
    let pack = pack.shared_pack();
    owner.stages().stage(StageKind::PackArchive).skip();
    let plan = plan_pack(&pack, &choices, automatic, context, &owner).await?;
    let task = owner.cancellation();
    let link = tokio::select! {
        biased;
        () = context.cancellation().cancelled() => {
            task.cancel();
            return Err(SchedulerError::Cancelled.into());
        }
        () = task.cancelled() => return Err(SchedulerError::Cancelled.into()),
        link = super::identify::find_link(data.clone(), archive, selected, task.clone()) => link,
    };
    let mut pending = PendingInstall::new(data, folder, plan, destination, owner).await?;
    pending.set_link(link);
    Ok(pending)
}

fn fetch_catalog<'a>(
    data: DataDir,
    pack: &'a CatalogPack,
    automatic: bool,
    minecraft: Option<(MinecraftRoot, String)>,
    owner: TaskOwner,
    context: &'a CommandContext<ModpackProgressEvent>,
) -> futures::future::BoxFuture<'a, Result<AwaitingOptions, ModpackInstallError>> {
    Box::pin(async move {
        let stage = owner.stages().stage(StageKind::PackArchive);
        stage.start();
        context.report(progress(&owner));
        let task = owner.cancellation();
        let source = tokio::select! {
            biased;
            () = context.cancellation().cancelled() => {
                task.cancel();
                return Err(SchedulerError::Cancelled.into());
            }
            () = task.cancelled() => return Err(SchedulerError::Cancelled.into()),
            source = catalog::resolve(&data, pack, &task) => source.map_err(ModpackInstallError::Preparation)?,
        };
        let archive = archive::acquire(&data, &source, &owner, context).await?;
        stage.done();
        Ok(AwaitingOptions {
            catalog: CatalogInstall {
                link: source.link,
                archive,
            },
            data,
            minecraft,
            automatic,
            owner,
            options: Vec::new(),
        })
    })
}

fn awaiting_labels<'a>(
    waiting: &'a AwaitingOptions,
    context: &'a CommandContext<ModpackProgressEvent>,
) -> futures::future::BoxFuture<'a, Result<Vec<super::ModpackOptionView>, ModpackInstallError>> {
    Box::pin(async move {
        let task = waiting.owner.cancellation();
        tokio::select! {
            biased;
            () = context.cancellation().cancelled() => {
                task.cancel();
                Err(SchedulerError::Cancelled.into())
            }
            () = task.cancelled() => Err(SchedulerError::Cancelled.into()),
            result = option_labels(waiting.catalog.archive.pack()) => Ok(result),
        }
    })
}

fn progress(owner: &TaskOwner) -> ModpackProgressEvent {
    ModpackProgressEvent {
        task: Some(owner.id()),
        ..ModpackProgressEvent::default()
    }
}

pub(super) fn plan_pack<'a>(
    pack: &'a axlauncher_modpack::Pack,
    selected: &'a BTreeSet<axlauncher_modpack::OptionId>,
    automatic: bool,
    context: &'a CommandContext<ModpackProgressEvent>,
    owner: &'a TaskOwner,
) -> futures::future::BoxFuture<'a, Result<axlauncher_modpack::InstallPlan, ModpackInstallError>> {
    Box::pin(async move {
        let policy = PlanOptions::default().with_auto_download_restricted(automatic);
        let stage = owner.stages().stage(StageKind::ResolvePack);
        stage.start();
        context.report(progress(owner));
        let task = owner.cancellation();
        let plan = tokio::select! {
            biased;
            () = context.cancellation().cancelled() => {
                task.cancel();
                return Err(SchedulerError::Cancelled.into());
            }
            () = task.cancelled() => return Err(SchedulerError::Cancelled.into()),
            result = pack.plan(selected, policy, &crate::desktop::curseforge::DesktopCurseForge) =>
                result.map_err(|error| ModpackInstallError::Preparation(error.to_string()))?,
        };
        stage.done();
        Ok(plan)
    })
}

impl Handler<ModpackCommand> for ModpackHandler {
    fn handle<'work>(
        &'work self,
        command: &'work EventEnvelope<ModpackCommand>,
        context: CommandContext<ModpackProgressEvent>,
        prepared: &'work mut Option<Prepared>,
    ) -> futures::future::BoxFuture<'work, Result<HandlerOutcome, ModpackInstallError>> {
        let handler = self.clone();
        Box::pin(async move {
            *prepared = Some(
                handler
                    .prepare(command.payload().0.clone(), *command.metadata(), context)
                    .await?,
            );
            Ok(HandlerOutcome::Continue)
        })
    }
}
