// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! User-visible download tasks and stage-scoped transfers.

use std::num::NonZeroU16;
use std::time::Instant;

use axlauncher_event::{EventCategory, EventPayload, LifecyclePhase};
use uuid::Uuid;

pub use super::download_options::DownloadOptions;

pub use super::download_center::DownloadCenter;
pub(super) use super::download_task::{TaskOwner, TaskStages};
pub(super) use super::download_transfer::StageDownloader;
use axlauncher_worker::Cancellation;

#[cfg(feature = "dev-tools")]
#[path = "debug.rs"]
pub mod debug;

/// Total received bytes for the Downloads page's throughput sample.
pub fn bytes_received() -> u64 {
    axlauncher_worker::downloads::stats().bytes_received
}

pub(super) fn minecraft(
    data: &axlauncher_storage::DataDir,
    options: &DownloadOptions,
) -> axlauncher_worker::downloads::Downloads {
    axlauncher_worker::downloads::Downloads::new(
        data.clone(),
        axlauncher_worker::downloads::Route::Mirrors(options.mirrors()),
    )
}

pub(super) fn untracked(
    data: &axlauncher_storage::DataDir,
    options: &DownloadOptions,
) -> impl axlauncher_download_spi::FileDownloader {
    minecraft(data, options)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TaskId(pub(super) Uuid);

impl std::fmt::Display for TaskId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallPurpose {
    JavaRuntime,
    Profile,
    NewInstance,
    Repair,
    GamePreparation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadTaskKind {
    Install { purpose: InstallPurpose },
    Modpack,
    ModpackUpgrade,
    ContentInstall,
    ContentSwitch,
    ContentUpgrade,
    CatalogFile,
    Diagnostic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageKind {
    PackArchive,
    ResolvePack,
    PackFiles,
    ManualFiles,
    Overrides,
    GameMetadata,
    LoaderInstaller,
    GameFiles,
    JavaRuntime,
    LoaderProcessors,
    ContentFiles,
    Publish,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageState {
    Pending,
    Running,
    Done,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    Running,
    NeedsAction(NeedsAction),
    Completed,
    Failed,
    Cancelled,
}

impl TaskState {
    pub const fn is_finished(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NeedsAction {
    ChooseOptions { count: usize },
    Review,
    ManualFiles { count: usize },
    Retry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskOutcome {
    Completed,
    Failed,
    Cancelled,
}

impl From<TaskOutcome> for TaskState {
    fn from(outcome: TaskOutcome) -> Self {
        match outcome {
            TaskOutcome::Completed => Self::Completed,
            TaskOutcome::Failed => Self::Failed,
            TaskOutcome::Cancelled => Self::Cancelled,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TaskSnapshot {
    id: TaskId,
    kind: DownloadTaskKind,
    label: String,
    state: TaskState,
    stages: Vec<StageSnapshot>,
    cancellable: bool,
    cancelling: bool,
    started: Instant,
    finished: Option<Instant>,
}

impl TaskSnapshot {
    pub(super) fn new(
        id: TaskId,
        kind: DownloadTaskKind,
        label: String,
        state: TaskState,
        stages: Vec<StageSnapshot>,
        timing: (Instant, Option<Instant>),
        cancellation: &Cancellation,
    ) -> Self {
        let (started, finished) = timing;
        Self {
            id,
            kind,
            label,
            state,
            stages,
            started,
            finished,
            cancellable: finished.is_none() && cancellation.is_pending(),
            cancelling: finished.is_none() && cancellation.is_cancelled(),
        }
    }

    pub const fn id(&self) -> TaskId {
        self.id
    }
    pub const fn kind(&self) -> DownloadTaskKind {
        self.kind
    }
    pub fn label(&self) -> &str {
        &self.label
    }
    pub const fn state(&self) -> TaskState {
        self.state
    }
    pub fn stages(&self) -> &[StageSnapshot] {
        &self.stages
    }
    pub const fn cancellable(&self) -> bool {
        self.cancellable
    }
    pub const fn cancelling(&self) -> bool {
        self.cancelling
    }

    pub const fn started(&self) -> Instant {
        self.started
    }
    pub const fn finished(&self) -> Option<Instant> {
        self.finished
    }
}

#[derive(Debug, Clone, Copy)]
pub struct StageSnapshot {
    kind: StageKind,
    state: StageState,
    counts: axlauncher_worker::downloads::ProgressSnapshot,
}

impl StageSnapshot {
    pub(super) const fn new(
        kind: StageKind,
        state: StageState,
        counts: axlauncher_worker::downloads::ProgressSnapshot,
    ) -> Self {
        Self {
            kind,
            state,
            counts,
        }
    }

    pub const fn kind(self) -> StageKind {
        self.kind
    }
    pub const fn state(self) -> StageState {
        self.state
    }
    pub const fn files_expected(self) -> usize {
        self.counts.expected_files
    }
    pub const fn files_done(self) -> usize {
        self.counts.done
    }
    pub const fn files_failed(self) -> usize {
        self.counts.failed
    }
    pub const fn bytes_expected(self) -> u64 {
        self.counts.expected_bytes
    }
    pub const fn bytes_received(self) -> u64 {
        self.counts.received
    }
}

#[derive(Debug, Clone, Copy, thiserror::Error)]
#[error("Downloads are shutting down.")]
pub struct DownloadsClosed;

/// A revision of the in-memory task list and stage structure.
#[derive(Clone, Copy)]
pub struct DownloadTasksChanged(u64);

impl DownloadTasksChanged {
    pub(super) const fn new(revision: u64) -> Self {
        Self(revision)
    }
    pub const fn revision(self) -> u64 {
        self.0
    }
}

impl EventPayload for DownloadTasksChanged {
    const CATEGORY: EventCategory = EventCategory::System;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

#[cfg(test)]
#[path = "../../../../tests/backend/core/src/downloads/contract.rs"]
mod tests;
