// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Separates the single task owner from cloneable handles for concurrent work.

use std::sync::Arc;

use axlauncher_download_spi::PackOrigins;
use axlauncher_storage::DataDir;
use axlauncher_worker::{Cancellation, downloads::TransferProgress};

use super::download_center::{Inner, Stage};
use super::downloads::{
    DownloadCenter, DownloadTaskKind, DownloadsClosed, NeedsAction, StageDownloader, StageKind,
    StageState, TaskId, TaskOutcome, TaskState,
};
use super::downloads::{DownloadOptions, minecraft};

pub struct TaskOwner {
    task: TaskStages,
    finished: bool,
}

#[derive(Clone)]
pub struct TaskStages {
    inner: Arc<Inner>,
    id: TaskId,
    cancellation: Cancellation,
}

#[derive(Clone)]
pub struct StageHandle {
    task: TaskStages,
    kind: StageKind,
}

impl DownloadCenter {
    pub(in crate::desktop) fn begin(
        &self,
        kind: DownloadTaskKind,
        label: &str,
        planned: &[StageKind],
    ) -> Result<TaskOwner, DownloadsClosed> {
        self.begin_cancellable(kind, label, planned, Cancellation::default())
    }

    pub(in crate::desktop) fn begin_cancellable(
        &self,
        kind: DownloadTaskKind,
        label: &str,
        planned: &[StageKind],
        cancellation: Cancellation,
    ) -> Result<TaskOwner, DownloadsClosed> {
        let id = self.0.insert(kind, label, planned, cancellation.clone())?;
        Ok(TaskOwner {
            task: TaskStages {
                inner: self.0.clone(),
                id,
                cancellation,
            },
            finished: false,
        })
    }
}

impl TaskOwner {
    pub fn id(&self) -> TaskId {
        self.task.id
    }
    pub fn stages(&self) -> TaskStages {
        self.task.clone()
    }
    pub fn cancellation(&self) -> Cancellation {
        self.task.cancellation()
    }

    pub fn needs_action(&self, action: NeedsAction) -> bool {
        let mut suspended = false;
        self.task.inner.update(self.id(), |entry| {
            suspended = self.task.cancellation.is_pending();
            suspended
                && std::mem::replace(&mut entry.state, TaskState::NeedsAction(action))
                    != TaskState::NeedsAction(action)
        });
        suspended
    }

    pub fn resume(&self) {
        self.task.set_state(TaskState::Running);
    }

    pub fn finish(mut self, outcome: TaskOutcome) {
        self.finished = true;
        self.task.inner.finish(self.task.id, Some(outcome));
    }
}

impl Drop for TaskOwner {
    fn drop(&mut self) {
        if !self.finished {
            self.task.inner.finish(self.task.id, None);
        }
    }
}

impl TaskStages {
    pub(in crate::desktop) fn id(&self) -> TaskId {
        self.id
    }

    pub fn stage(&self, kind: StageKind) -> StageHandle {
        StageHandle {
            task: self.clone(),
            kind,
        }
    }

    pub fn cancellation(&self) -> Cancellation {
        self.cancellation.clone()
    }

    pub fn begin_commit(&self) -> bool {
        let mut started = false;
        self.inner.update(self.id, |_| {
            started = self.cancellation.begin_commit();
            started
        });
        started
    }

    pub(in crate::desktop) fn abort_commit(&self) {
        self.inner.abort_commit(self.id);
    }

    pub(in crate::desktop) fn retry_game_stages(&self) {
        self.reset_stages(|kind| kind.is_install() && kind != StageKind::JavaRuntime);
    }

    pub fn reset_install_stages(&self) {
        self.reset_stages(StageKind::is_install);
    }

    pub(in crate::desktop) fn reset_stage(&self, kind: StageKind) {
        self.reset_stages(|stage| stage == kind);
    }

    fn reset_stages(&self, include: impl Fn(StageKind) -> bool) {
        self.inner.update(self.id, |entry| {
            entry
                .stages
                .iter_mut()
                .filter(|stage| include(stage.kind))
                .for_each(|stage| *stage = Stage::new(stage.kind));
            true
        });
    }

    fn set_state(&self, state: TaskState) {
        self.inner.update(self.id, |entry| {
            std::mem::replace(&mut entry.state, state) != state
        });
    }
}

impl StageKind {
    fn is_install(self) -> bool {
        matches!(
            self,
            Self::GameMetadata
                | Self::LoaderInstaller
                | Self::GameFiles
                | Self::JavaRuntime
                | Self::LoaderProcessors
        )
    }
}

impl StageHandle {
    pub(in crate::desktop) fn received_bytes(&self) -> u64 {
        self.progress()
            .map_or(0, |progress| progress.snapshot().received)
    }
    pub fn start(&self) {
        self.transition(StageState::Running);
    }
    pub fn done(&self) {
        self.transition(StageState::Done);
    }
    pub fn fail(&self) {
        self.transition(StageState::Failed);
    }
    pub(in crate::desktop) fn settle(&self, success: bool) {
        self.transition(if success {
            StageState::Done
        } else {
            StageState::Failed
        });
    }

    pub fn skip(&self) {
        self.transition(StageState::Skipped);
    }

    pub fn set_expected(&self, files: usize, bytes: u64) {
        if let Some(progress) = self.progress() {
            progress.set_expected(files, bytes);
        }
    }

    pub(in crate::desktop) fn observe_processed(&self, processed: usize, total: usize) {
        if let Some(progress) = self.progress() {
            progress.observe_processed(processed, total);
        }
    }

    pub fn downloader(&self, options: &DownloadOptions, data: &DataDir) -> StageDownloader {
        StageDownloader::new(minecraft(data, options), self.progress())
    }

    pub fn pack_downloader(&self, data: &DataDir, origins: PackOrigins) -> StageDownloader {
        StageDownloader::new(
            axlauncher_worker::downloads::Downloads::new(
                data.clone(),
                axlauncher_worker::downloads::Route::Pack(origins),
            ),
            self.progress(),
        )
    }

    fn transition(&self, next: StageState) {
        self.update(|stage| stage.transition(next));
    }

    fn progress(&self) -> Option<Arc<TransferProgress>> {
        let mut result = None;
        self.update(|stage| {
            result = Some(Arc::clone(&stage.progress));
            false
        });
        result
    }

    fn update(&self, update: impl FnOnce(&mut Stage) -> bool) {
        self.task.inner.update(self.task.id, |entry| {
            entry
                .stages
                .iter_mut()
                .find(|stage| stage.kind == self.kind)
                .is_some_and(update)
        });
    }
}

impl Stage {
    fn transition(&mut self, next: StageState) -> bool {
        matches!(self.state, StageState::Pending | StageState::Running)
            && std::mem::replace(&mut self.state, next) != next
    }
}
