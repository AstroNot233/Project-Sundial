// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio_util::sync::CancellationToken;

use axlauncher_event::{EventBus, EventScope};
use axlauncher_storage::DataDir;

use super::{ActiveProject, ContentTasks, admission_error};
use crate::desktop::content::{
    ContentFailure, ContentInstance, ContentStage, ProjectRef, RefreshError, RefreshOutcome,
    RefreshTicket, observe::ContentObservation, project, runtime,
};

impl ContentTasks {
    pub(in crate::desktop::events::content) fn force_project(
        self: &Arc<Self>,
        bus: &EventBus,
        data: &DataDir,
        instance: &ContentInstance,
        project_ref: &ProjectRef,
    ) -> Result<RefreshTicket, RefreshError> {
        let runtime = runtime().ok_or(RefreshError::Runtime)?;
        let scope = self.scope(instance.directory());
        let mut state = self.lock_state();
        if state.closed {
            return Err(RefreshError::Closed);
        }
        let directory = instance.game_directory();
        if !state.allows_refresh(directory) {
            return Err(RefreshError::Busy);
        }
        if let Some(active) = state
            .projects
            .get(directory)
            .and_then(|projects| projects.get(project_ref))
        {
            return active.ticket_for(scope);
        }
        if state.full() {
            return Err(RefreshError::Busy);
        }
        let terminal = bus
            .reserve(EventScope::System, Duration::ZERO)
            .map_err(admission_error)?;
        let ticket = RefreshTicket {
            terminal: terminal.id(),
        };
        let stop = self.shutdown.child_token();
        state
            .projects
            .entry(directory.to_owned())
            .or_default()
            .insert(
                project_ref.clone(),
                ActiveProject {
                    scope,
                    ticket,
                    stop: stop.clone(),
                },
            );
        let admission = ProjectAdmission {
            tasks: Arc::clone(self),
            directory: directory.to_owned(),
            project: project_ref.clone(),
            stop,
        };
        let observe = ContentObservation::project(bus.clone(), scope, terminal);
        runtime.spawn(Arc::clone(self).run_project(
            data.clone(),
            instance.clone(),
            admission,
            observe,
        ));
        Ok(ticket)
    }

    async fn run_project(
        self: Arc<Self>,
        data: DataDir,
        instance: ContentInstance,
        admission: ProjectAdmission,
        mut observe: ContentObservation,
    ) {
        let permit = tokio::select! {
            biased;
            () = admission.stop.cancelled() => None,
            permit = self.active.acquire() => permit.ok(),
        };
        let Some(_permit) = permit else {
            observe.finish(RefreshOutcome::Canceled);
            return;
        };
        observe.progress(ContentStage::Resolving, self.next_revision(), 0, 0, 0);
        let project_ref = admission.project.clone();
        let stop = admission.stop.clone();
        let outcome = project::start(data, instance, project_ref, stop)
            .await
            .unwrap_or(RefreshOutcome::Failed(ContentFailure::EndedWithoutOutcome));
        observe.settle_progress().await;
        observe.finish(if admission.stop.is_cancelled() {
            RefreshOutcome::Canceled
        } else {
            outcome
        });
    }
}

impl ActiveProject {
    fn ticket_for(&self, scope: EventScope) -> Result<RefreshTicket, RefreshError> {
        (self.scope == scope)
            .then_some(self.ticket)
            .ok_or(RefreshError::Busy)
    }
}

struct ProjectAdmission {
    tasks: Arc<ContentTasks>,
    directory: PathBuf,
    project: ProjectRef,
    stop: CancellationToken,
}

impl Drop for ProjectAdmission {
    fn drop(&mut self) {
        let mut state = self.tasks.lock_state();
        let projects = state
            .projects
            .get_mut(&self.directory)
            .expect("active project refresh");
        projects.remove(&self.project);
        if projects.is_empty() {
            state.projects.remove(&self.directory);
        }
        self.tasks.wake_refresh_waiters();
    }
}

#[cfg(test)]
#[path = "../../../../../../../tests/apps/core/src/desktop/events/content/tasks/project_refresh.rs"]
mod tests;
