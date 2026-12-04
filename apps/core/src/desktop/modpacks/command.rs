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

use super::install::{PendingInstall, PreparedInstall};
use super::suspended::Suspended;
use super::{
    ModpackInspectView, ModpackInstallError, ModpackInstallResult, ModpackProgressEvent,
    ModpackResume,
};
use crate::desktop::data::DataRoot;
use crate::desktop::downloads::{DownloadCenter, StageKind};
use crate::desktop::installation::MinecraftPackSource;
use crate::desktop::settings::DownloadOptions;

#[derive(Clone)]
enum Source {
    New {
        data: DataDir,
        pack: ModpackInspectView,
        selected: BTreeSet<String>,
        automatic: bool,
        minecraft: Option<MinecraftRoot>,
    },
    Resume {
        resume: ModpackResume,
        skip_manual: bool,
    },
}

/// Inputs for a fresh or resumed attempt, with no backend execution handles.
#[derive(Clone)]
pub struct ModpackRequest {
    source: Source,
    folder: String,
    options: DownloadOptions,
    local: BTreeMap<String, PathBuf>,
}

impl ModpackRequest {
    pub fn install(
        data: impl Into<DataRoot>,
        pack: ModpackInspectView,
        selected: BTreeSet<String>,
        automatic: bool,
        folder: String,
        options: DownloadOptions,
        minecraft: Option<MinecraftRoot>,
    ) -> Self {
        Self {
            source: Source::New {
                data: data.into().0,
                pack,
                selected,
                automatic,
                minecraft,
            },
            folder,
            options,
            local: BTreeMap::new(),
        }
    }

    pub fn resume(
        resume: ModpackResume,
        folder: String,
        options: DownloadOptions,
        local: BTreeMap<String, PathBuf>,
    ) -> Self {
        Self {
            source: Source::Resume {
                resume,
                skip_manual: false,
            },
            folder,
            options,
            local,
        }
    }

    pub fn skip_manual(resume: ModpackResume, folder: String, options: DownloadOptions) -> Self {
        Self {
            source: Source::Resume {
                resume,
                skip_manual: true,
            },
            folder,
            options,
            local: BTreeMap::new(),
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
    type Prepared = PreparedInstall;
    type Output = ModpackInstallResult;
    type Error = ModpackInstallError;
}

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
        &self,
        request: ModpackRequest,
        metadata: EventMetadata,
        context: CommandContext<ModpackProgressEvent>,
    ) -> Result<PreparedInstall, ModpackInstallError> {
        let ModpackRequest {
            source,
            folder,
            options,
            local,
        } = request;
        let name = ProfileFolderName::new(&folder)?;
        context.report(ModpackProgressEvent::default());
        let pending = match source {
            Source::New {
                data,
                pack,
                selected,
                automatic,
                minecraft,
            } => {
                let selected = pack.selected_options(&selected)?;
                let pack = pack.shared_pack();
                let owner = super::install::begin_task(&self.downloads, &folder)?;
                let plan = plan_pack(&pack, &selected, automatic, &context, &owner).await?;
                let destination = minecraft.map(|root| (root, folder, minecraft_source(&pack)));
                PendingInstall::new(data, name.clone(), plan, destination, owner).await?
            }
            Source::Resume {
                resume,
                skip_manual,
            } => {
                let mut pending = self
                    .suspended
                    .take(&resume)
                    .ok_or(ModpackInstallError::ResumeUnavailable)?;
                pending.resume(skip_manual);
                pending
            }
        };
        pending
            .prepare(
                name,
                options,
                local,
                metadata,
                context,
                self.game_preparer(),
            )
            .await
    }
}

async fn plan_pack(
    pack: &axlauncher_modpack::Pack,
    selected: &BTreeSet<axlauncher_modpack::OptionId>,
    automatic: bool,
    context: &CommandContext<ModpackProgressEvent>,
    owner: &crate::desktop::downloads::TaskOwner,
) -> Result<axlauncher_modpack::InstallPlan, ModpackInstallError> {
    let policy = PlanOptions::default().with_auto_download_restricted(automatic);
    let stage = owner.stages().stage(StageKind::ResolvePack);
    let task_cancel = owner.cancellation();
    stage.start();
    let plan = tokio::select! {
        biased;
        () = context.cancellation().cancelled() => {
            task_cancel.cancel();
            return Err(SchedulerError::Cancelled.into());
        }
        () = task_cancel.cancelled() => return Err(SchedulerError::Cancelled.into()),
        result = pack.plan(selected, policy, &crate::desktop::curseforge::DesktopCurseForge) =>
            result.map_err(|error| ModpackInstallError::Preparation(error.to_string()))?,
    };
    stage.done();
    Ok(plan)
}

fn minecraft_source(pack: &axlauncher_modpack::Pack) -> MinecraftPackSource {
    MinecraftPackSource {
        provider: pack.source().label().to_owned(),
        project_id: None,
        version_id: pack.version().to_owned(),
        file_name: pack.file_name().map(str::to_owned),
    }
}

impl Handler<ModpackCommand> for ModpackHandler {
    fn handle<'work>(
        &'work self,
        command: &'work EventEnvelope<ModpackCommand>,
        context: CommandContext<ModpackProgressEvent>,
        prepared: &'work mut Option<PreparedInstall>,
    ) -> futures::future::BoxFuture<'work, Result<HandlerOutcome, ModpackInstallError>> {
        Box::pin(async move {
            *prepared = Some(
                self.prepare(command.payload().0.clone(), *command.metadata(), context)
                    .await?,
            );
            Ok(HandlerOutcome::Continue)
        })
    }
}
