// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Facade values and typed events for desktop modpack installation.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;
use std::num::NonZeroU16;
use std::sync::Arc;

use crate::desktop::downloads::{DownloadsClosed, TaskId};
use axlauncher_event::{EventCategory, EventPayload, EventScope, LifecyclePhase};
use axlauncher_install::prepare::Progress as GameProgress;
use axlauncher_modpack::{OptionId, Pack, PackSource};
use axlauncher_scheduler_backend::{Cancellation, SchedulerError};
use tokio::sync::oneshot;
use uuid::Uuid;

use super::identify::LocalArchive;

/// A selectable file in an inspected pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModpackOptionView {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) curseforge: bool,
}

impl ModpackOptionView {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn is_curseforge(&self) -> bool {
        self.curseforge
    }
}

/// The read-only preview of one inspected pack.
#[derive(Clone)]
pub struct ModpackInspectView {
    pub(super) pack: Arc<Pack>,
    loader: Option<(String, String)>,
    restricted: bool,
    pub(super) local: Option<LocalArchive>,
}

impl ModpackInspectView {
    pub(super) fn new(pack: Pack, local: Option<LocalArchive>) -> Self {
        let loader = pack
            .game()
            .loader()
            .map(|(kind, version)| (kind.to_string(), version.to_owned()));
        let restricted = pack.source() == PackSource::CurseForge;
        Self {
            pack: Arc::new(pack),
            loader,
            restricted,
            local,
        }
    }

    pub fn name(&self) -> &str {
        self.pack.name()
    }

    pub fn version(&self) -> &str {
        self.pack.version()
    }

    pub fn source_label(&self) -> &'static str {
        self.pack.source().label()
    }

    pub fn minecraft_version(&self) -> &str {
        self.pack.game().minecraft()
    }

    pub fn loader(&self) -> Option<(&str, &str)> {
        self.loader
            .as_ref()
            .map(|(kind, version)| (kind.as_str(), version.as_str()))
    }

    pub fn required_count(&self) -> usize {
        self.pack.required_count()
    }

    pub fn bundled_count(&self) -> usize {
        self.pack.bundled_count()
    }

    /// CurseForge files without a public URL can use the official CDN.
    pub fn has_restricted_downloads(&self) -> bool {
        self.restricted
    }

    pub fn options(&self) -> Vec<ModpackOptionView> {
        self.pack
            .optional_files()
            .iter()
            .map(|file| ModpackOptionView {
                id: file.id().key().to_owned(),
                label: file.label().to_owned(),
                curseforge: file.curseforge_project().is_some(),
            })
            .collect()
    }

    pub(super) fn shared_pack(&self) -> Arc<Pack> {
        Arc::clone(&self.pack)
    }

    pub(super) fn selected_options(
        &self,
        selected: &BTreeSet<String>,
    ) -> Result<BTreeSet<OptionId>, ModpackInstallError> {
        selected_options(&self.pack, selected)
    }
}

pub(super) fn selected_options(
    pack: &Pack,
    selected: &BTreeSet<String>,
) -> Result<BTreeSet<OptionId>, ModpackInstallError> {
    let by_key: BTreeMap<_, _> = pack
        .optional_files()
        .iter()
        .map(|file| (file.id().key(), file.id()))
        .collect();
    selected
        .iter()
        .map(|id| {
            by_key
                .get(id.as_str())
                .map(|option| (*option).clone())
                .ok_or_else(|| ModpackInstallError::UnknownOption(id.clone()))
        })
        .collect()
}

/// A file the user must provide from its official page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManualFilePrompt {
    pub(super) path: String,
    pub(super) url: String,
    pub(super) reason: Option<String>,
}

impl ManualFilePrompt {
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }
}

/// The pack half of a modpack attempt's latest progress.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ModpackPackState {
    #[default]
    Planning,
    Fetching {
        done_bytes: u64,
        total_bytes: u64,
    },
    Downloading {
        processed: usize,
        total: usize,
        done_bytes: u64,
        total_bytes: u64,
    },
    Supplying,
    ManualFiles,
    Copying,
    Ready,
    Failed,
    Publishing,
}

/// The game half of a modpack attempt's latest progress.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ModpackGameState {
    #[default]
    Pending,
    Preparing(ModpackGameStage),
    Ready,
    Failed,
}

/// Installer stages shown while the required game version is prepared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModpackGameStage {
    Version,
    Downloading { processed: usize, total: usize },
    Loader,
    Java,
    RuntimeFiles { processed: usize, total: usize },
    Processors,
    CheckingFiles,
    Finishing,
}

impl From<GameProgress> for ModpackGameStage {
    fn from(progress: GameProgress) -> Self {
        match progress {
            GameProgress::Version => Self::Version,
            GameProgress::Downloading { processed, total } => {
                Self::Downloading { processed, total }
            }
            GameProgress::Loader => Self::Loader,
            GameProgress::Java => Self::Java,
            GameProgress::RuntimeFiles { processed, total } => {
                Self::RuntimeFiles { processed, total }
            }
            GameProgress::Processors => Self::Processors,
            GameProgress::CheckingFiles => Self::CheckingFiles,
            GameProgress::Finishing => Self::Finishing,
        }
    }
}

/// One latest-value progress sample for an installation attempt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModpackProgressEvent {
    pub task: Option<TaskId>,
    pub pack: ModpackPackState,
    pub game: ModpackGameState,
}

impl EventPayload for ModpackProgressEvent {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Progress;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

/// The committed result of one modpack attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModpackTerminalOutcome {
    Installed {
        root_data_packs: bool,
        instance: crate::desktop::instance_model::InstanceId,
    },
    NeedsFiles {
        manual_files: usize,
        error: Option<String>,
    },
    NeedsOptions {
        count: usize,
    },
    Failed {
        reason: String,
    },
    Cancelled,
}

/// The one reliable terminal event for a modpack attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModpackInstallTerminal {
    pub(super) outcome: ModpackTerminalOutcome,
}

impl ModpackInstallTerminal {
    pub fn outcome(&self) -> &ModpackTerminalOutcome {
        &self.outcome
    }
}

/// The private result paired with a modpack attempt's delivered terminal.
pub struct ModpackInstallResult {
    pub(super) terminal: ModpackInstallTerminal,
    pub(super) manual_files: Vec<ManualFilePrompt>,
    pub(super) options: Vec<ModpackOptionView>,
    pub(super) resume: Option<ModpackResume>,
}

/// A private-result token identifying an attempt that can be resumed once.
#[derive(Clone)]
pub struct ModpackResume {
    pub(super) key: Uuid,
    pub(super) _lease: Arc<oneshot::Sender<()>>,
    pub(super) minecraft: bool,
    pub(super) task: TaskId,
}

impl ModpackResume {
    pub fn task_id(&self) -> TaskId {
        self.task
    }

    pub fn is_minecraft(&self) -> bool {
        self.minecraft
    }
}

impl ModpackInstallResult {
    pub fn outcome(&self) -> &ModpackTerminalOutcome {
        self.terminal.outcome()
    }

    pub fn into_resume(self) -> (Option<ModpackResume>, Vec<ManualFilePrompt>) {
        (self.resume, self.manual_files)
    }

    pub fn options(&self) -> &[ModpackOptionView] {
        &self.options
    }
}

impl EventPayload for ModpackInstallTerminal {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Completed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

/// A selected archive could not be read as a supported modpack.
#[derive(Debug)]
pub struct ModpackInspectError(pub(super) String);

impl fmt::Display for ModpackInspectError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for ModpackInspectError {}

impl From<SchedulerError> for ModpackInspectError {
    fn from(error: SchedulerError) -> Self {
        Self(error.to_string())
    }
}

/// A modpack attempt's admission or execution error.
#[derive(Debug, thiserror::Error)]
pub enum ModpackInstallError {
    #[error(transparent)]
    Scheduler(#[from] SchedulerError),
    #[error(transparent)]
    DownloadsClosed(#[from] DownloadsClosed),
    #[error(transparent)]
    Folder(#[from] io::Error),
    #[error("The modpack option {0:?} is not available.")]
    UnknownOption(String),
    #[error("{0}")]
    Preparation(String),
    #[error("This modpack attempt is no longer waiting for manual files.")]
    ResumeUnavailable,
}

/// Cancels one modpack command and identifies its progress subscription.
pub struct ModpackCancellation {
    pub(super) signal: Cancellation,
    pub(super) submitted: bool,
    scope: EventScope,
}

impl Default for ModpackCancellation {
    fn default() -> Self {
        Self {
            signal: Cancellation::default(),
            submitted: false,
            scope: EventScope::Installation(uuid::Uuid::new_v4()),
        }
    }
}

impl ModpackCancellation {
    pub fn scope(&self) -> EventScope {
        self.scope
    }

    pub fn cancel(&self) {
        self.signal.cancel();
    }
}

impl Drop for ModpackCancellation {
    fn drop(&mut self) {
        self.cancel();
    }
}
