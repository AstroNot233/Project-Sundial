// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Attribution follows the ordered progress and file replies from one install worker.

use std::cell::Cell;

use axlauncher_install::prepare::Progress;
use axlauncher_install_runtime::session::Update;

use crate::desktop::downloads::{StageKind, TaskStages};

pub(in crate::desktop) const GAME_STAGES: [StageKind; 5] = [
    StageKind::GameMetadata,
    StageKind::LoaderInstaller,
    StageKind::GameFiles,
    StageKind::JavaRuntime,
    StageKind::LoaderProcessors,
];

pub(super) struct InstallStages {
    stages: TaskStages,
    current: Cell<Option<StageKind>>,
}

impl InstallStages {
    pub(super) fn new(stages: TaskStages) -> Self {
        Self {
            stages,
            current: Cell::new(None),
        }
    }

    pub(super) fn active(&self) -> Result<StageKind, String> {
        self.current.get().ok_or_else(|| {
            "The installation worker relayed a file before reporting its phase.".to_owned()
        })
    }

    pub(super) fn update(&self, update: &Update) {
        match *update {
            Update::Progress(progress) => self.progress(progress),
            Update::RetryingAfterJava => {
                self.done();
                self.stages.retry_game_stages();
            }
            Update::Cancelled => (),
        }
    }

    fn progress(&self, progress: Progress) {
        let next = match progress {
            Progress::Version => StageKind::GameMetadata,
            Progress::Loader => StageKind::LoaderInstaller,
            Progress::CheckingFiles | Progress::Downloading { .. } => StageKind::GameFiles,
            Progress::Java | Progress::RuntimeFiles { .. } => StageKind::JavaRuntime,
            Progress::Processors => StageKind::LoaderProcessors,
            Progress::Finishing => return,
        };
        if self.current.get() != Some(next) {
            self.done();
            self.current.set(Some(next));
            self.stages.stage(next).start();
        }
        if let Progress::Downloading { processed, total }
        | Progress::RuntimeFiles { processed, total } = progress
        {
            self.stages.stage(next).observe_processed(processed, total);
        }
    }

    pub(super) fn done(&self) {
        if let Some(kind) = self.current.take() {
            self.stages.stage(kind).done();
        }
    }

    pub(super) fn fail(&self) {
        if let Some(kind) = self.current.take() {
            self.stages.stage(kind).fail();
        }
    }
}
