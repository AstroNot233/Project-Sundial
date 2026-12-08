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

use super::catalog::CatalogPack;
use super::install::{PendingInstall, PreparedInstall, begin_pack_task, begin_task};
use super::options::{AwaitingOptions, awaiting_labels, fetch_catalog};
use super::request::{ModpackRequest, ResumeChoice, Source};
use super::suspended::{Suspended, SuspendedAttempt};
use super::{ModpackInstallError, ModpackInstallResult, ModpackProgressEvent, ModpackResume};
use crate::desktop::content::{ContentClient, ContentInstance};
use crate::desktop::downloads::{DownloadCenter, DownloadTaskKind, StageKind, TaskOwner};
use crate::desktop::settings::DownloadOptions;

pub(super) enum Prepared {
    Install(Box<PreparedInstall>),
    Options(Box<AwaitingOptions>),
    Review(Box<super::upgrade::AwaitingReview>),
}

pub(super) enum Planned {
    Install(Box<PendingInstall>),
    Review(Box<super::upgrade::AwaitingReview>),
    Options(Box<AwaitingOptions>),
}

struct InstallPreparation {
    folder: ProfileFolderName,
    options: DownloadOptions,
    local: BTreeMap<String, PathBuf>,
    metadata: EventMetadata,
    context: CommandContext<ModpackProgressEvent>,
    run_game: super::install::game::PrepareGame,
    content: ContentClient,
    downloads: DownloadCenter,
}

impl InstallPreparation {
    async fn local(
        self,
        data: DataDir,
        pack: (super::ModpackInspectView, BTreeSet<String>, bool),
        minecraft: Option<(MinecraftRoot, String)>,
        owner: TaskOwner,
    ) -> Result<Prepared, ModpackInstallError> {
        let pending = prepare_local(
            data,
            self.folder.clone(),
            minecraft,
            owner,
            pack,
            &self.context,
        )
        .await?;
        self.finish(pending).await
    }

    async fn catalog(
        self,
        data: DataDir,
        pack: CatalogPack,
        automatic: bool,
        minecraft: Option<(MinecraftRoot, String)>,
        owner: TaskOwner,
    ) -> Result<Prepared, ModpackInstallError> {
        let waiting =
            fetch_catalog(data, &pack, automatic, minecraft, owner, &self.context).await?;
        self.choose(waiting, pack.preselected).await
    }

    async fn upgrade(
        self,
        data: DataDir,
        source: ContentInstance,
        update: super::PackUpdate,
    ) -> Result<Prepared, ModpackInstallError> {
        let owner = begin_pack_task(
            &self.downloads,
            update.version().number.as_str(),
            DownloadTaskKind::ModpackUpgrade,
        )?;
        let catalog = update.catalog();
        let target = super::upgrade::UpgradeTarget {
            source,
            installed: update.installed,
        };
        let content = self
            .content
            .bind(crate::desktop::data::DataRoot(data.clone()));
        let old = super::upgrade::with_installed_lock(&data, &content, &target).await?;
        let mut waiting = fetch_catalog(data, &catalog, true, None, owner, &self.context).await?;
        waiting.catalog.link.options =
            super::options::upgrade_defaults(&waiting, &target.installed, &old).await?;
        waiting.upgrade = Some(target);
        self.choose(waiting, None).await
    }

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
        let planned = waiting
            .plan(
                self.folder.clone(),
                selected.unwrap_or_default(),
                &self.context,
                &self.content,
            )
            .await?;
        self.finish_plan(planned).await
    }

    async fn finish_plan(self, planned: Planned) -> Result<Prepared, ModpackInstallError> {
        match planned {
            Planned::Install(pending) => self.finish(*pending).await,
            Planned::Review(waiting) => Ok(Prepared::Review(waiting)),
            Planned::Options(waiting) => Ok(Prepared::Options(waiting)),
        }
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
    content: ContentClient,
    downloads: DownloadCenter,
    #[cfg(test)]
    pub(super) prepare_game: super::install::game::PrepareGame,
}

impl ModpackHandler {
    pub(super) fn new(
        suspended: Suspended,
        downloads: DownloadCenter,
        content: ContentClient,
    ) -> Self {
        Self {
            suspended,
            content,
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
        let folder = request.folder;
        let preparation = InstallPreparation {
            folder: ProfileFolderName::new(&folder)?,
            options: request.options,
            local: request.local,
            metadata,
            context,
            run_game: self.game_preparer(),
            content: self.content.clone(),
            downloads: self.downloads.clone(),
        };
        match request.source {
            Source::Resume { resume, choice } => {
                let planned = self.resume(&resume, choice, &preparation).await?;
                preparation.finish_plan(planned).await
            }
            Source::New {
                data,
                pack,
                selected,
                automatic,
                minecraft,
            } => {
                let owner = begin_task(&self.downloads, &folder)?;
                preparation
                    .local(
                        data,
                        (pack, selected, automatic),
                        minecraft.map(|root| (root, folder)),
                        owner,
                    )
                    .await
            }
            Source::Catalog {
                data,
                pack,
                automatic,
                minecraft,
            } => {
                let owner = begin_task(&self.downloads, &folder)?;
                preparation
                    .catalog(
                        data,
                        pack,
                        automatic,
                        minecraft.map(|root| (root, folder)),
                        owner,
                    )
                    .await
            }
            Source::Upgrade {
                data,
                instance,
                update,
            } => preparation.upgrade(data, instance, *update).await,
        }
    }

    async fn resume(
        &self,
        resume: &ModpackResume,
        choice: ResumeChoice,
        preparation: &InstallPreparation,
    ) -> Result<Planned, ModpackInstallError> {
        let folder = preparation.folder.clone();
        match (self.suspended.take(resume, &choice), choice) {
            (Some(SuspendedAttempt::Files(mut pending)), ResumeChoice::Files { skip_manual }) => {
                pending.resume(skip_manual);
                Ok(Planned::Install(pending))
            }
            (Some(SuspendedAttempt::Options(waiting)), ResumeChoice::Options(selected)) => {
                waiting
                    .plan(folder, selected, &preparation.context, &self.content)
                    .await
            }
            (Some(SuspendedAttempt::Review(waiting)), ResumeChoice::Review(decision)) => waiting
                .accept(decision, folder)
                .await
                .map(|pending| Planned::Install(Box::new(pending))),
            (Some(SuspendedAttempt::Review(waiting)), ResumeChoice::EditUpgradeOptions) => {
                Ok(Planned::Options(Box::new(waiting.edit_options())))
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
    let mut plan = plan_pack(&pack, &choices, automatic, context, &owner).await?;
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
    if link.is_some() {
        super::identify::files::identify_plan(&data, &mut plan, &task).await?;
    }
    let mut pending = PendingInstall::new(data, folder, plan, destination, owner).await?;
    pending.set_link(link);
    Ok(pending)
}

pub(super) fn progress(owner: &TaskOwner) -> ModpackProgressEvent {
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
