// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeSet, rc::Rc};

use axlauncher_core::desktop::content::{
    ContentDestination, ContentInstallReport, ContentInstance, ContentOperation, ContentOutput,
    ContentPlan, DesktopContent, OperationError, ProjectRef, ResourceKind,
};
use axlauncher_scheduler::{FrontendScheduler, UiKey};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{App, AsyncApp, Context, Window, WindowExt};

use crate::{
    i18n::{interpolate, tr},
    ui_scheduler::{submit_latest_window_reply, submit_window_reply},
};

const REVIEW_KEY: UiKey = "content-cart.review";
const INSTALL_KEY: UiKey = "content-cart.install";
#[path = "view.rs"]
mod view;
#[path = "world.rs"]
mod world;
use view::optional_pages;

type Installed = Rc<dyn Fn(&ContentInstallReport, &mut App)>;

pub(crate) struct ReviewRequest {
    pub(crate) service: DesktopContent,
    pub(crate) instance: ContentInstance,
    pub(crate) kind: ResourceKind,
    pub(crate) roots: Vec<ProjectRef>,
}

pub(crate) fn open(
    request: ReviewRequest,
    name: &str,
    ui: FrontendScheduler,
    installed: Installed,
    window: &mut Window,
    cx: &mut App,
) {
    let title = interpolate(tr(cx, "content-cart.review-title"), &[("name", name)]);
    let review = cx.new(|cx| Review::new(request, ui, installed, window, cx));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog.title(title.clone()).child(review.clone())
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Loading,
    ChooseWorld,
    Ready,
    Failed(&'static str),
    Installing,
    Installed,
}

struct Review {
    request: ReviewRequest,
    ui: FrontendScheduler,
    installed: Installed,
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
        installed: Installed,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let mut view = Self {
            request,
            ui,
            installed,
            plan: None,
            state: State::Loading,
            accepted: BTreeSet::new(),
            optional_page: 1,
            worlds: None,
            world: None,
        };
        view.reload(window, cx);
        view
    }

    fn reload(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        if self.request.kind == ResourceKind::DataPack {
            self.load_worlds(window, cx);
        } else {
            self.load(window, cx);
        }
    }

    fn load(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        let Some(destination) = self.destination() else {
            return;
        };
        self.state = State::Loading;
        let reply = self.request.service.plan(
            &self.request.instance,
            destination,
            self.request.roots.clone(),
            self.accepted.iter().cloned().collect(),
        );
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

    fn destination(&self) -> Option<ContentDestination> {
        Some(match self.request.kind {
            ResourceKind::Mod => ContentDestination::Mods,
            ResourceKind::ResourcePack => ContentDestination::ResourcePacks,
            ResourceKind::ShaderPack => ContentDestination::ShaderPacks,
            ResourceKind::DataPack => ContentDestination::DataPacks(self.world.clone()?),
            _ => return None,
        })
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
        let operation = match self.request.service.install(plan) {
            Ok(operation) => operation,
            Err(error) => {
                self.state = State::Failed(install_error(error));
                cx.notify();
                return;
            }
        };
        self.state = State::Installing;
        let receipt = self.installed.clone();
        let app = cx.to_async();
        submit_window_reply(
            &self.ui,
            INSTALL_KEY,
            install_with_receipt(operation, app, receipt),
            |view, result, _, _| match result {
                Ok(_) => view.state = State::Installed,
                Err(error) => view.state = State::Failed(install_error(error)),
            },
            window,
            cx,
        );
        cx.notify();
    }

    fn ready_plan(&self) -> Option<&ContentPlan> {
        let plan = self.plan.as_ref()?;
        (self.state == State::Ready && plan.unresolved().is_empty()).then_some(plan)
    }
}

async fn install_with_receipt(
    operation: ContentOperation<ContentInstallReport>,
    app: AsyncApp,
    receipt: Installed,
) -> Result<ContentOutput<ContentInstallReport>, OperationError> {
    let result = operation.result().await?;
    app.update(|cx| receipt(&result.report, cx));
    Ok(result)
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
