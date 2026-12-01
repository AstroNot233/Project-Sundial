// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axlauncher_event::{EventBus, EventScope};
use axlauncher_storage::DataDir;

use super::{ContentTasks, State, admission_error};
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
        let mut state = self.state.lock().expect("content tasks");
        if state.closed {
            return Err(RefreshError::Closed);
        }
        if let Some(ticket) = state.projects.get(project_ref) {
            return Ok(*ticket);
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
        state.projects.insert(project_ref.clone(), ticket);
        let admission = ProjectAdmission {
            state: Arc::clone(&self.state),
            project: project_ref.clone(),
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
            () = self.shutdown.cancelled() => None,
            permit = self.active.acquire() => permit.ok(),
        };
        let Some(_permit) = permit else {
            observe.finish(RefreshOutcome::Canceled);
            return;
        };
        observe.progress(ContentStage::Resolving, self.next_revision(), 0, 0, 0);
        let project_ref = admission.project.clone();
        let stop = self.shutdown.child_token();
        let outcome = tokio::task::spawn_blocking(move || {
            project::refresh(data, instance, project_ref, stop)
        })
        .await
        .unwrap_or(RefreshOutcome::Failed(ContentFailure::EndedWithoutOutcome));
        observe.settle_progress().await;
        observe.finish(outcome);
    }
}

struct ProjectAdmission {
    state: Arc<Mutex<State>>,
    project: ProjectRef,
}

impl Drop for ProjectAdmission {
    fn drop(&mut self) {
        self.state
            .lock()
            .expect("content tasks")
            .projects
            .remove(&self.project);
    }
}
