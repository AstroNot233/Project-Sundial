// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Facade values and typed events for desktop modpack installation.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;
use std::num::NonZeroU16;
use std::path::PathBuf;
use std::sync::Arc;

use crate::desktop::downloads::{DownloadsClosed, TaskId};
use axlauncher_event::{EventCategory, EventPayload, EventScope, LifecyclePhase};
use axlauncher_modpack::{OptionId, Pack, PackSource};
use axlauncher_scheduler_backend::{Cancellation, SchedulerError};
use tokio::sync::oneshot;
use uuid::Uuid;

pub(super) mod progress;
pub(super) mod review;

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

#[derive(Clone)]
pub(super) struct LocalArchive {
    pub(super) path: PathBuf,
    pub(super) original: ArchiveStamp,
    pub(super) source: PackSource,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ArchiveStamp {
    pub(super) size: u64,
    pub(super) modified: std::time::SystemTime,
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
    NeedsReview,
    Upgraded {
        instance: crate::desktop::instance_model::InstanceId,
        backup_cleanup_failed: bool,
    },
    UpgradeDrift,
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
    pub(super) preselected: BTreeSet<String>,
    pub(super) review: Option<review::PackUpgradeReview>,
    pub(super) resume: Option<ModpackResume>,
}

/// A private-result token identifying an attempt that can be resumed once.
#[derive(Clone)]
pub struct ModpackResume {
    pub(super) key: Uuid,
    pub(super) _lease: Arc<oneshot::Sender<()>>,
    pub(super) minecraft: bool,
    pub(super) task: TaskId,
    pub(super) upgrade: bool,
}

impl ModpackResume {
    pub fn task_id(&self) -> TaskId {
        self.task
    }

    pub fn is_minecraft(&self) -> bool {
        self.minecraft
    }

    pub fn is_upgrade(&self) -> bool {
        self.upgrade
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

    pub fn preselected(&self) -> &BTreeSet<String> {
        &self.preselected
    }

    pub fn review(&self) -> Option<&review::PackUpgradeReview> {
        self.review.as_ref()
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
    #[error("This modpack attempt is no longer waiting for that action.")]
    ResumeUnavailable,
    #[error("The instance changed during the update. Review the changes again.")]
    UpgradeDrift,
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
