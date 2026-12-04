// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The settings command, its one module handler and its staged change list.

use std::num::{NonZeroU16, NonZeroU32, NonZeroU64};
use std::path::PathBuf;
use std::time::Duration;
use uuid::Uuid;

use axlauncher_domain::normalize_game_language;
use axlauncher_event::{
    CallbackOptions, EventCategory, EventEnvelope, EventPayload, LifecyclePhase,
};
use axlauncher_scheduler_backend::{Command, Handler, HandlerOutcome, Reply, SchedulerError};
use axlauncher_state::SettingsChange;

use super::{DownloadSource, LauncherLanguage, SettingsSnapshot, SourcePreference, ThemeChoice};

/// A settings document write that was committed and published.
#[derive(Debug, Clone)]
pub struct SettingsCommitted {
    pub(super) change: SettingsChangeView,
    pub(super) snapshot: SettingsSnapshot,
    pub(super) paths: axlauncher_storage::DataDir,
}

impl SettingsCommitted {
    pub fn change(&self) -> &SettingsChangeView {
        &self.change
    }

    pub fn paths(&self) -> &axlauncher_storage::DataDir {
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
}

impl std::fmt::Display for SettingsCommandError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Scheduler(error) => write!(formatter, "The settings change failed: {error}"),
            Self::Settings(error) => error.fmt(formatter),
            Self::InvalidGameLanguage => {
                formatter.write_str("The game language is not a valid locale code.")
            }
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
    Environment {
        theme: Option<ThemeChoice>,
        default_game_language: Option<String>,
    },
}

/// One settings mutation submitted through the backend scheduler.
#[derive(Debug, Clone)]
pub enum SettingsRequest {
    Workspace(Option<PathBuf>),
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
pub type SettingsReply = Reply<Option<EventEnvelope<SettingsCommitted>>, SettingsCommandError>;

/// The staging result produced by the settings handler.
#[derive(Debug, Clone)]
pub struct PreparedSettings {
    pub(super) view: SettingsChangeView,
    pub(super) changes: Vec<SettingsChange>,
    pub(super) roots: Option<super::roots::RootChange>,
}

/// The command type entering the settings pipeline.
#[derive(Debug, Clone)]
pub struct SettingsCommand {
    pub(super) request: SettingsRequest,
}

impl EventPayload for SettingsCommand {
    const CATEGORY: EventCategory = EventCategory::System;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

impl Command for SettingsCommand {
    type Prepared = PreparedSettings;
    type Output = Option<EventEnvelope<SettingsCommitted>>;
    type Error = SettingsCommandError;
}

/// The module's single settings handler.
pub(super) struct SettingsHandler;

/// The handler's source label, priority and deadline.
pub(super) const SETTINGS_HANDLER: CallbackOptions =
    CallbackOptions::new("settings", 0, Duration::from_secs(5));

impl Handler<SettingsCommand> for SettingsHandler {
    fn handle(
        &self,
        command: &EventEnvelope<SettingsCommand>,
        prepared: &mut Option<PreparedSettings>,
    ) -> futures::future::BoxFuture<'_, Result<HandlerOutcome, SettingsCommandError>> {
        let result = prepare(command).map(|prepared_settings| {
            *prepared = Some(prepared_settings);
            HandlerOutcome::Continue
        });
        Box::pin(async move { result })
    }
}

/// Validates one request and builds its staged change list.
pub(super) fn prepare(
    command: &EventEnvelope<SettingsCommand>,
) -> Result<PreparedSettings, SettingsCommandError> {
    use super::roots::RootChange;
    match &command.payload().request {
        SettingsRequest::Workspace(path) => Ok(root(
            SettingsChangeView::Workspace,
            RootChange::Workspace(path.clone()),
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
        changes: Vec::new(),
        roots: Some(change),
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
        changes: vec![
            SettingsChange::DownloadConnections(connections),
            SettingsChange::DownloadSpeedLimit(bytes_per_second),
        ],
        roots: None,
    }
}

fn single(view: SettingsChangeView, change: SettingsChange) -> PreparedSettings {
    PreparedSettings {
        view,
        changes: vec![change],
        roots: None,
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
        changes,
        roots: None,
    })
}
