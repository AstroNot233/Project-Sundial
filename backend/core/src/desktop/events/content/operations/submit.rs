// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_event::{EventEnvelope, EventOrigin};
use axlauncher_scheduler_backend::{Cancellation, Reply};
use futures::channel::oneshot;

use super::super::super::{
    ContentInstallReport, ContentInstance, ContentPlan, ContentRemoval, ContentSelection,
    DesktopContent, OperationError, RemovalReport, SetEnabledOutcome, SwitchReport, UpgradeReport,
    VersionRef,
};
use super::{ContentCommand, ContentOutput, ContentRequest, Report};

/// The pending reply for an admitted content mutation.
#[must_use = "await the operation to receive its report"]
pub struct ContentOperation<R> {
    reply: Reply<ContentOutput<Report>, OperationError>,
    report: fn(Report) -> Option<R>,
}

impl<R> ContentOperation<R> {
    pub async fn result(self) -> Result<ContentOutput<R>, OperationError> {
        let ContentOutput { report, revision } = self.reply.await?;
        let report = (self.report)(report).ok_or(OperationError::Runtime)?;
        Ok(ContentOutput { report, revision })
    }
}

impl DesktopContent {
    fn submit<R>(
        &self,
        instance: &ContentInstance,
        request: ContentRequest,
        report: fn(Report) -> Option<R>,
    ) -> Result<ContentOperation<R>, OperationError> {
        let reply = self.submit_request(instance, request, Cancellation::default())?;
        Ok(ContentOperation { reply, report })
    }

    pub(in super::super) fn submit_request(
        &self,
        instance: &ContentInstance,
        request: ContentRequest,
        cancellation: Cancellation,
    ) -> Result<Reply<ContentOutput<Report>, OperationError>, OperationError> {
        let command = ContentCommand {
            data: self.data.clone(),
            instance: instance.clone(),
            request,
        };
        self.pipeline.try_submit_cancellable(
            EventEnvelope::new(
                self.tasks.scope(instance.game_directory()),
                EventOrigin::User,
                command,
            ),
            cancellation,
        )
    }

    /// Submits the plan and reports when its Downloads task has been registered.
    pub fn install(
        &self,
        plan: ContentPlan,
    ) -> Result<
        (
            ContentOperation<ContentInstallReport>,
            oneshot::Receiver<()>,
        ),
        OperationError,
    > {
        let instance = plan.placement().0.clone();
        let (started, admission) = oneshot::channel();
        let operation = self.submit(
            &instance,
            ContentRequest::Install(plan, std::sync::Mutex::new(Some(started))),
            |report| match report {
                Report::Install(report) => Some(report),
                _ => None,
            },
        )?;
        Ok((operation, admission))
    }

    pub fn remove(
        &self,
        instance: &ContentInstance,
        items: Vec<ContentSelection>,
        removal: ContentRemoval,
    ) -> Result<ContentOperation<RemovalReport>, OperationError> {
        self.submit(
            instance,
            ContentRequest::Remove(items, removal),
            |report| match report {
                Report::Remove(report) => Some(report),
                _ => None,
            },
        )
    }

    /// Enables or disables an indexed mod using its filename counterpart.
    pub fn set_enabled(
        &self,
        instance: &ContentInstance,
        selection: ContentSelection,
        enabled: bool,
    ) -> Result<ContentOperation<SetEnabledOutcome>, OperationError> {
        self.submit(
            instance,
            ContentRequest::SetEnabled(selection, enabled),
            |report| match report {
                Report::SetEnabled(report) => Some(report),
                _ => None,
            },
        )
    }

    pub fn switch(
        &self,
        instance: &ContentInstance,
        selection: ContentSelection,
        version: VersionRef,
    ) -> Result<ContentOperation<SwitchReport>, OperationError> {
        self.submit(
            instance,
            ContentRequest::Switch(selection, version),
            |report| match report {
                Report::Switch(report) => Some(report),
                _ => None,
            },
        )
    }

    pub fn upgrade(
        &self,
        instance: &ContentInstance,
        items: Vec<ContentSelection>,
    ) -> Result<ContentOperation<UpgradeReport>, OperationError> {
        self.submit(
            instance,
            ContentRequest::Upgrade(items),
            |report| match report {
                Report::Upgrade(report) => Some(report),
                _ => None,
            },
        )
    }
}
