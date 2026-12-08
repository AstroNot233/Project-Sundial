// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use axlauncher_core::desktop::{
    downloads::TaskId,
    modpacks::{
        ModpackCancellation, ModpackInstallError, ModpackInstallResult, ModpackOptionView,
        ModpackResume, ModpackTerminalOutcome,
    },
};
use axlauncher_ui::{App, AppContext, Entity, Task};

use super::{DiscoverPack, ManualDownloads};
use crate::modpacks::view::Progress;

pub(crate) struct Attempt {
    pub(super) folder: String,
    pub(super) task: Option<TaskId>,
    pub(crate) phase: Phase,
    pub(crate) discover: Option<DiscoverPack>,
    pub(crate) last_percent: Option<f32>,
    pub(super) _watcher: Task<()>,
}

pub(crate) enum Phase {
    Running {
        cancellation: ModpackCancellation,
        progress: Progress,
        manual: Option<Entity<ManualDownloads>>,
    },
    NeedsFiles {
        resume: ModpackResume,
        manual: Entity<ManualDownloads>,
    },
    NeedsOptions {
        resume: ModpackResume,
        options: Vec<ModpackOptionView>,
        selected: BTreeSet<String>,
    },
    Retry {
        resume: ModpackResume,
        error: Option<String>,
    },
    Finished(ModpackTerminalOutcome),
}

impl Attempt {
    pub(crate) fn progress(&self) -> Option<Progress> {
        match self.phase {
            Phase::Running { progress, .. } => Some(progress),
            _ => None,
        }
    }

    pub(crate) fn manual(&self) -> Option<&Entity<ManualDownloads>> {
        match &self.phase {
            Phase::NeedsFiles { manual, .. } => Some(manual),
            _ => None,
        }
    }

    pub(in crate::modpacks) fn resume(&self) -> Option<&ModpackResume> {
        match &self.phase {
            Phase::NeedsFiles { resume, .. }
            | Phase::Retry { resume, .. }
            | Phase::NeedsOptions { resume, .. } => Some(resume),
            _ => None,
        }
    }

    pub(in crate::modpacks) fn error(&self) -> Option<&str> {
        match &self.phase {
            Phase::Retry { error, .. } => error.as_deref(),
            Phase::Finished(ModpackTerminalOutcome::Failed { reason }) => Some(reason),
            _ => None,
        }
    }

    pub(in crate::modpacks) fn picking(&self, app: &App) -> bool {
        self.manual()
            .is_some_and(|manual| manual.read(app).picking())
    }

    pub(super) fn settle(
        &mut self,
        result: Result<ModpackInstallResult, ModpackInstallError>,
        app: &mut App,
    ) -> ModpackTerminalOutcome {
        let (outcome, resume, files, options) = match result {
            Ok(result) => {
                let outcome = result.outcome().clone();
                let options = result.options().to_vec();
                let (resume, files) = result.into_resume();
                (outcome, resume, files, options)
            }
            Err(error) => (
                ModpackTerminalOutcome::Failed {
                    reason: error.to_string(),
                },
                None,
                Vec::new(),
                Vec::new(),
            ),
        };
        let previous = std::mem::replace(&mut self.phase, Phase::Finished(outcome.clone()));
        let Some(resume) = resume else {
            return outcome;
        };
        self.task = Some(resume.task_id());
        self.phase = if matches!(outcome, ModpackTerminalOutcome::NeedsOptions { .. }) {
            Phase::NeedsOptions {
                resume,
                options,
                selected: BTreeSet::new(),
            }
        } else if files.is_empty() {
            let error = match &outcome {
                ModpackTerminalOutcome::NeedsFiles { error, .. } => error.clone(),
                _ => None,
            };
            Phase::Retry { resume, error }
        } else {
            let manual = match previous {
                Phase::Running {
                    manual: Some(manual),
                    ..
                } => manual,
                _ => app.new(|_| ManualDownloads::default()),
            };
            ManualDownloads::replace_pending(&manual, files, app);
            Phase::NeedsFiles { resume, manual }
        };
        outcome
    }
}
