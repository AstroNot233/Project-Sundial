// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The settings command, its one module handler and its staged change list.

use std::num::{NonZeroU16, NonZeroU32, NonZeroU64};
use std::path::PathBuf;
use std::time::Duration;
use uuid::Uuid;

use axlauncher_domain::memory::MemoryAllocation;
use axlauncher_domain::normalize_game_language;
use axlauncher_event::{
    CallbackOptions, EventCategory, EventEnvelope, EventPayload, LifecyclePhase,
};
use axlauncher_scheduler_backend::{
    Cancellation, Command, CommandContext, Handler, HandlerOutcome, Reply, SchedulerError,
};
use axlauncher_state::SettingsChange;
use axlauncher_storage::DataDir;
use axlauncher_worker::instance_settings::{Edit, ValidatedEdit};

use super::super::instance_settings::{EditError, check_edit, different_edit};
use super::{
    DownloadSource, GlobalHeap, LauncherLanguage, SettingsSnapshot, SourcePreference, ThemeChoice,
};

/// A settings document write that was committed and published.
#[derive(Debug, Clone)]
pub struct SettingsCommitted {
    pub(super) change: SettingsChangeView,
    pub(super) snapshot: SettingsSnapshot,
    pub(super) paths: super::super::data::DataRoot,
}

impl SettingsCommitted {
    pub fn change(&self) -> &SettingsChangeView {
        &self.change
    }

    pub fn paths(&self) -> &super::super::data::DataRoot {
        &self.paths
    }

    pub fn snapshot(&self) -> &SettingsSnapshot {
        &self.snapshot
    }
}

impl EventPayload for SettingsCommitted {
    const CATEGORY: EventCategory = EventCategory::System;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

/// The one terminal outcome of a settings request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsOutcome {
    Committed,
    Unchanged,
    Failed,
}

/// A settings request terminal. Always published exactly once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsRequestSettled {
    pub(super) outcome: SettingsOutcome,
}

impl SettingsRequestSettled {
    pub const fn outcome(self) -> SettingsOutcome {
        self.outcome
    }
}

impl EventPayload for SettingsRequestSettled {
    const CATEGORY: EventCategory = EventCategory::System;
    const PHASE: LifecyclePhase = LifecyclePhase::Completed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

/// A settings command that did not commit.
#[derive(Debug)]
pub enum SettingsCommandError {
    Scheduler(SchedulerError),
    Settings(axlauncher_state::SettingsError),
    InvalidGameLanguage,
    HeapEdit(EditError),
}

impl std::fmt::Display for SettingsCommandError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Scheduler(error) => write!(formatter, "The settings change failed: {error}"),
            Self::Settings(error) => error.fmt(formatter),
            Self::InvalidGameLanguage => {
                formatter.write_str("The game language is not a valid locale code.")
            }
            Self::HeapEdit(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for SettingsCommandError {}

impl From<SchedulerError> for SettingsCommandError {
    fn from(error: SchedulerError) -> Self {
        Self::Scheduler(error)
    }
}

impl From<axlauncher_state::SettingsError> for SettingsCommandError {
    fn from(error: axlauncher_state::SettingsError) -> Self {
        Self::Settings(error)
    }
}

/// The kind of change carried by a committed settings event.
#[derive(Debug, Clone)]
pub enum SettingsChangeView {
    Workspace,
    MinecraftRoots,
    Theme(ThemeChoice),
    LauncherLanguage(LauncherLanguage),
    DefaultGameLanguage(String),
    DownloadLimits {
        connections: NonZeroU32,
        bytes_per_second: Option<NonZeroU64>,
    },
    DownloadSource(DownloadSource, SourcePreference),
    FallenProxy(bool),
    Doh(bool),
    GlobalHeap(MemoryAllocation),
    Environment {
        theme: Option<ThemeChoice>,
        default_game_language: Option<String>,
    },
}

/// One settings mutation submitted through the backend scheduler.
#[derive(Debug, Clone)]
pub enum SettingsRequest {
    Workspace(Option<PathBuf>),
    CancelWorkspaceChange,
    AddMinecraftRoot(PathBuf),
    RemoveMinecraftRoot(Uuid),
    Theme(ThemeChoice),
    LauncherLanguage(LauncherLanguage),
    DefaultGameLanguage(String),
    DownloadLimits {
        connections: NonZeroU32,
        bytes_per_second: Option<NonZeroU64>,
    },
    DownloadSource(DownloadSource, SourcePreference),
    FallenProxy(bool),
    Doh(bool),
    Environment {
        theme: Option<ThemeChoice>,
        default_game_language: Option<String>,
    },
}

/// A request-private reply with the published commit, if the write changed the document.
pub type SettingsReply =
    Reply<Option<super::super::events::EventView<SettingsCommitted>>, SettingsCommandError>;

/// The staging result produced by the settings handler.
#[derive(Debug, Clone)]
pub struct PreparedSettings {
    pub(super) view: SettingsChangeView,
    pub(super) mutation: SettingsMutation,
}

#[derive(Debug, Clone)]
pub(super) enum SettingsMutation {
    Changes(Vec<SettingsChange>),
    Roots(super::roots::RootChange),
    Heap {
        expected: MemoryAllocation,
        memory: MemoryAllocation,
    },
}

#[derive(Debug, Clone)]
pub(super) enum SettingsEdit {
    Preferences(SettingsRequest),
    GlobalHeap {
        expected: MemoryAllocation,
        choice: GlobalHeap,
    },
}

/// The command type entering the settings pipeline.
#[derive(Debug, Clone)]
pub struct SettingsCommand(pub(super) SettingsEdit);

impl EventPayload for SettingsCommand {
    const CATEGORY: EventCategory = EventCategory::System;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

impl Command for SettingsCommand {
    type Progress = ();
    type Prepared = PreparedSettings;
    type Output = Option<super::super::events::EventView<SettingsCommitted>>;
    type Error = SettingsCommandError;
}

/// The module's single settings handler.
pub(super) struct SettingsHandler(pub(super) DataDir);

/// Allows time for cold worker startup and validation before the commit boundary.
pub(super) const SETTINGS_HANDLER: CallbackOptions =
    CallbackOptions::new("settings", 0, Duration::from_secs(30));

impl SettingsHandler {
    async fn prepare(
        &self,
        edit: &SettingsEdit,
        cancellation: &Cancellation,
    ) -> Result<PreparedSettings, SettingsCommandError> {
        match edit {
            SettingsEdit::Preferences(request) => prepare(request),
            SettingsEdit::GlobalHeap { expected, choice } => {
                prepare_heap(&self.0, *expected, *choice, cancellation).await
            }
        }
    }
}

impl Handler<SettingsCommand> for SettingsHandler {
    fn handle<'work>(
        &'work self,
        command: &'work EventEnvelope<SettingsCommand>,
        context: CommandContext<()>,
        prepared: &'work mut Option<PreparedSettings>,
    ) -> futures::future::BoxFuture<'work, Result<HandlerOutcome, SettingsCommandError>> {
        Box::pin(async move {
            *prepared = Some(
                self.prepare(&command.payload().0, context.cancellation())
                    .await?,
            );
            Ok(HandlerOutcome::Continue)
        })
    }
}

async fn prepare_heap(
    data: &DataDir,
    expected: MemoryAllocation,
    choice: GlobalHeap,
    cancellation: &Cancellation,
) -> Result<PreparedSettings, SettingsCommandError> {
    let edit = Edit::GlobalHeap(choice);
    let accepted = tokio::select! {
        biased;
        () = cancellation.cancelled() => return Err(SchedulerError::Cancelled.into()),
        reply = check_edit(data, &edit) => reply.map_err(SettingsCommandError::HeapEdit)?,
    };
    let ValidatedEdit::GlobalHeap(memory) = accepted else {
        return Err(SettingsCommandError::HeapEdit(different_edit()));
    };
    Ok(PreparedSettings {
        view: SettingsChangeView::GlobalHeap(memory),
        mutation: SettingsMutation::Heap { expected, memory },
    })
}

/// Validates one request and builds its staged change list.
fn prepare(request: &SettingsRequest) -> Result<PreparedSettings, SettingsCommandError> {
    use super::roots::RootChange;
    match request {
        SettingsRequest::Workspace(path) => Ok(root(
            SettingsChangeView::Workspace,
            RootChange::Workspace(path.clone()),
        )),
        SettingsRequest::CancelWorkspaceChange => Ok(root(
            SettingsChangeView::Workspace,
            RootChange::CancelWorkspace,
        )),
        SettingsRequest::AddMinecraftRoot(path) => Ok(root(
            SettingsChangeView::MinecraftRoots,
            RootChange::Add(path.clone()),
        )),
        SettingsRequest::RemoveMinecraftRoot(id) => Ok(root(
            SettingsChangeView::MinecraftRoots,
            RootChange::Remove(*id),
        )),
        SettingsRequest::Theme(theme) => Ok(single(
            SettingsChangeView::Theme(*theme),
            SettingsChange::Theme(*theme),
        )),
        SettingsRequest::LauncherLanguage(language) => Ok(single(
            SettingsChangeView::LauncherLanguage(*language),
            SettingsChange::LauncherLanguage(*language),
        )),
        SettingsRequest::DefaultGameLanguage(raw) => {
            let language =
                normalize_game_language(raw).ok_or(SettingsCommandError::InvalidGameLanguage)?;
            Ok(single(
                SettingsChangeView::DefaultGameLanguage(language.clone()),
                SettingsChange::DefaultGameLanguage(language),
            ))
        }
        SettingsRequest::DownloadLimits {
            connections,
            bytes_per_second,
        } => Ok(download_limits(*connections, *bytes_per_second)),
        SettingsRequest::DownloadSource(source, preference) => Ok(single(
            SettingsChangeView::DownloadSource(*source, *preference),
            SettingsChange::DownloadSource(*source, *preference),
        )),
        SettingsRequest::FallenProxy(enabled) => Ok(single(
            SettingsChangeView::FallenProxy(*enabled),
            SettingsChange::FallenProxy(*enabled),
        )),
        SettingsRequest::Doh(enabled) => Ok(single(
            SettingsChangeView::Doh(*enabled),
            SettingsChange::Doh(*enabled),
        )),
        SettingsRequest::Environment {
            theme,
            default_game_language,
        } => environment(theme, default_game_language),
    }
}

fn root(view: SettingsChangeView, change: super::roots::RootChange) -> PreparedSettings {
    PreparedSettings {
        view,
        mutation: SettingsMutation::Roots(change),
    }
}

fn download_limits(
    connections: NonZeroU32,
    bytes_per_second: Option<NonZeroU64>,
) -> PreparedSettings {
    PreparedSettings {
        view: SettingsChangeView::DownloadLimits {
            connections,
            bytes_per_second,
        },
        mutation: SettingsMutation::Changes(vec![
            SettingsChange::DownloadConnections(connections),
            SettingsChange::DownloadSpeedLimit(bytes_per_second),
        ]),
    }
}

fn single(view: SettingsChangeView, change: SettingsChange) -> PreparedSettings {
    PreparedSettings {
        view,
        mutation: SettingsMutation::Changes(vec![change]),
    }
}

fn environment(
    theme: &Option<ThemeChoice>,
    default_game_language: &Option<String>,
) -> Result<PreparedSettings, SettingsCommandError> {
    let language = default_game_language
        .as_deref()
        .map(|raw| normalize_game_language(raw).ok_or(SettingsCommandError::InvalidGameLanguage))
        .transpose()?;
    let mut changes = Vec::with_capacity(2);
    if let Some(theme) = theme {
        changes.push(SettingsChange::Theme(*theme));
    }
    if let Some(language) = &language {
        changes.push(SettingsChange::DefaultGameLanguage(language.clone()));
    }
    Ok(PreparedSettings {
        view: SettingsChangeView::Environment {
            theme: *theme,
            default_game_language: language,
        },
        mutation: SettingsMutation::Changes(changes),
    })
}
