// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeSet, rc::Rc};

use axlauncher_core::desktop::content::{
    ContentError, ContentInstallReport, ContentInstance, ContentOperation, ContentOutput,
    ContentPlan, DesktopContent, OperationError, ProjectRef, ResourceKind,
};
use axlauncher_scheduler::{FrontendScheduler, UiKey};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{App, AsyncApp, Context, Window, WindowExt};

use crate::{
    i18n::{interpolate, tr},
    ui_scheduler::{submit_latest_window_reply, submit_window_reply},
};

use super::{Analysis, destination};

const REVIEW_KEY: UiKey = "content-cart.review";
const INSTALL_KEY: UiKey = "content-cart.install";
const ADMISSION_KEY: UiKey = "content-cart.install-admission";
#[path = "view.rs"]
mod view;
#[path = "world.rs"]
mod world;
use view::optional_pages;

type InstallFinished = Rc<dyn Fn(Result<&ContentInstallReport, OperationError>, &mut App)>;

pub(crate) struct ReviewRequest {
    pub(crate) service: DesktopContent,
    pub(crate) instance: ContentInstance,
    pub(crate) kind: ResourceKind,
    pub(crate) roots: Vec<ProjectRef>,
    pub(crate) analysis: Option<Analysis>,
}

pub(crate) fn open(
    request: ReviewRequest,
    name: &str,
    ui: FrontendScheduler,
    finished: InstallFinished,
    window: &mut Window,
    cx: &mut App,
) {
    let title = interpolate(tr(cx, "content-cart.review-title"), &[("name", name)]);
    let review = cx.new(|cx| Review::new(request, ui, finished, window, cx));
    window.open_dialog(cx, move |dialog, _, cx| {
        let dismissible = review.read(cx).state != State::Installing;
        dialog
            .title(title.clone())
            .close_button(dismissible)
            .overlay_closable(dismissible)
            .keyboard(dismissible)
            .child(review.clone())
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Loading,
    ChooseWorld,
    Ready,
    Failed(&'static str),
    Installing,
}

struct Review {
    request: ReviewRequest,
    ui: FrontendScheduler,
    finished: InstallFinished,
    plan: Option<ContentPlan>,
    state: State,
    accepted: BTreeSet<ProjectRef>,
    optional_page: usize,
    worlds: Option<world::WorldPicker>,
    world: Option<String>,
}

impl Review {
    fn new(
        request: ReviewRequest,
        ui: FrontendScheduler,
        finished: InstallFinished,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let mut view = Self {
            request,
            ui,
            finished,
            plan: None,
            state: State::Loading,
            accepted: BTreeSet::new(),
            optional_page: 1,
            worlds: None,
            world: None,
        };
        match view.request.analysis.take() {
            Some(Analysis::Plan(reply)) => view.await_plan(reply, window, cx),
            Some(Analysis::Worlds(reply)) => view.await_worlds(reply, window, cx),
            None => view.reload(window, cx),
        }
        view
    }

    fn reload(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        if self.request.kind == ResourceKind::DataPack && self.world.is_none() {
            self.load_worlds(window, cx);
        } else {
            self.load(window, cx);
        }
    }

    fn load(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        let Some(destination) = destination(self.request.kind, self.world.as_deref()) else {
            return;
        };
        let service = self.request.service.clone();
        let instance = self.request.instance.clone();
        let roots = self.request.roots.clone();
        let accepted = self.accepted.iter().cloned().collect();
        self.await_plan(
            async move { service.plan(&instance, destination, roots, accepted).await },
            window,
            cx,
        );
    }

    fn await_plan(
        &mut self,
        reply: impl Future<Output = Result<ContentPlan, ContentError>> + 'static,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.state = State::Loading;
        submit_latest_window_reply(
            &self.ui,
            REVIEW_KEY,
            reply,
            |view, result, _, _| match result {
                Ok(plan) => {
                    view.optional_page = view.optional_page.min(optional_pages(&plan).max(1));
                    view.plan = Some(plan);
                    view.state = State::Ready;
                }
                Err(error) => {
                    tracing::debug!(%error, "content review query failed");
                    view.state = State::Failed("content-cart.review-failed");
                }
            },
            window,
            cx,
        );
        cx.notify();
    }

    fn change_optional(
        &mut self,
        project: ProjectRef,
        checked: bool,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        if checked {
            self.accepted.insert(project);
        } else {
            self.accepted.remove(&project);
        }
        self.load(window, cx);
    }

    fn install(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        let Some(plan) = self.ready_plan().cloned() else {
            return;
        };
        let (operation, admission) = match self.request.service.install(plan) {
            Ok(operation) => operation,
            Err(error) => {
                self.state = State::Failed(install_error(error));
                cx.notify();
                return;
            }
        };
        self.state = State::Installing;
        submit_window_reply(
            &self.ui,
            ADMISSION_KEY,
            admission,
            Self::close_after_admission,
            window,
            cx,
        );
        let receipt = self.finished.clone();
        let app = cx.to_async();
        submit_window_reply(
            &self.ui,
            INSTALL_KEY,
            install_with_receipt(operation, app, receipt),
            Self::show_install_error,
            window,
            cx,
        );
        cx.notify();
    }

    fn close_after_admission(
        &mut self,
        admitted: Result<(), futures::channel::oneshot::Canceled>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if admitted.is_ok() {
            window.close_dialog(cx);
        }
    }

    fn show_install_error(
        &mut self,
        result: Result<ContentOutput<ContentInstallReport>, OperationError>,
        _: &mut Window,
        _: &mut Context<'_, Self>,
    ) {
        if let Err(error) = result {
            self.state = State::Failed(install_error(error));
        }
    }

    fn ready_plan(&self) -> Option<&ContentPlan> {
        let plan = self.plan.as_ref()?;
        (self.state == State::Ready && plan.unresolved().is_empty()).then_some(plan)
    }
}

async fn install_with_receipt(
    operation: ContentOperation<ContentInstallReport>,
    app: AsyncApp,
    receipt: InstallFinished,
) -> Result<ContentOutput<ContentInstallReport>, OperationError> {
    let result = operation.result().await;
    app.update(|cx| {
        receipt(
            result
                .as_ref()
                .map(|output| &output.report)
                .map_err(|&error| error),
            cx,
        )
    });
    result
}

fn install_error(error: OperationError) -> &'static str {
    match error {
        OperationError::Stale => "content-cart.stale",
        OperationError::Unresolved => "content-cart.unresolved",
        OperationError::Running => "content-index.running",
        OperationError::Busy => "content-index.busy",
        OperationError::TargetExists => "content-index.target-exists",
        OperationError::InstanceChanged => "content-index.instance-changed",
        OperationError::Cancelled => "downloads.cancelled",
        OperationError::Closed | OperationError::Runtime => "content-index.operation-failed",
    }
}
