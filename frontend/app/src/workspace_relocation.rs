// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Startup window for a pending workspace move or cleanup.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use axlauncher_core::desktop::events::{DesktopEvents, DesktopLifecycle, EventScope, EventView};
use axlauncher_core::desktop::workspace_relocation::{
    WorkspaceRelocationClient, WorkspaceRelocationError, WorkspaceRelocationPhase,
    WorkspaceRelocationProgress, WorkspaceRelocationResult,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, App, Bounds, Button, ButtonVariants, Context, Disableable, Label, Progress,
    Render, TitlebarOptions, Window, WindowBounds, WindowOptions, h_flex, kit, px, size, v_flex,
};

use crate::event_subscriptions::PanelSubscriptions;
use crate::i18n::{interpolate, tr};

pub(super) fn open(
    cx: &mut App,
    client: WorkspaceRelocationClient,
    events: &DesktopEvents,
    lifecycle: Rc<RefCell<DesktopLifecycle>>,
    flush_logs: Rc<dyn Fn()>,
) {
    let title = tr(cx, "workspace-relocation.title");
    let bounds = Bounds::centered(None, size(px(520.), px(300.)), cx);
    let result = kit::open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(440.), px(260.))),
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
                ..Default::default()
            }),
            app_id: Some(crate::APP_ID.to_owned()),
            ..Default::default()
        },
        cx,
        |window, cx| {
            cx.new(|cx| RelocationView::new(client, events, lifecycle, flush_logs, window, cx))
        },
    );
    if let Err(error) = result {
        tracing::error!(%error, "could not open the workspace relocation window");
        cx.quit();
    }
}

struct RelocationView {
    client: WorkspaceRelocationClient,
    lifecycle: Rc<RefCell<DesktopLifecycle>>,
    flush_logs: Rc<dyn Fn()>,
    cancel: Arc<AtomicBool>,
    progress: Option<WorkspaceRelocationProgress>,
    error: Option<WorkspaceRelocationError>,
    _subscriptions: PanelSubscriptions,
}

impl RelocationView {
    fn new(
        client: WorkspaceRelocationClient,
        events: &DesktopEvents,
        lifecycle: Rc<RefCell<DesktopLifecycle>>,
        flush_logs: Rc<dyn Fn()>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let mut subscriptions = PanelSubscriptions::new(EventScope::System);
        subscriptions.subscribe_latest(events, "workspace-relocation", Self::progress_changed, cx);
        let mut view = Self {
            client,
            lifecycle,
            flush_logs,
            cancel: Arc::default(),
            progress: None,
            error: None,
            _subscriptions: subscriptions,
        };
        let weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, Self::request_close).unwrap_or(true)
        });
        view.start(false, window, cx);
        view
    }

    fn request_close(&mut self, cx: &mut Context<'_, Self>) -> bool {
        if self.error.is_some() {
            return true;
        }
        self.cancel(cx);
        false
    }

    fn progress_changed(
        &mut self,
        progress: &EventView<WorkspaceRelocationProgress>,
        cx: &mut Context<'_, Self>,
    ) {
        self.progress = Some(progress.payload().clone());
        cx.notify();
    }

    fn start(&mut self, keep_current: bool, window: &Window, cx: &mut Context<'_, Self>) {
        self.progress = None;
        self.error = None;
        self.cancel = Arc::default();
        let reply = if keep_current {
            self.client.keep_current()
        } else {
            self.client.start(Arc::clone(&self.cancel))
        };
        cx.spawn_in(window, async move |view, cx| {
            let result = reply.await;
            let update = view.update_in(cx, |view, window, cx| view.finished(result, window, cx));
            drop(update.inspect_err(
                |error| tracing::debug!(%error, "workspace relocation window closed"),
            ));
        })
        .detach();
        cx.notify();
    }

    fn finished(
        &mut self,
        result: Result<WorkspaceRelocationResult, WorkspaceRelocationError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (data, notice) = match result {
            Ok(WorkspaceRelocationResult::Completed { data, notice }) => (data, notice),
            Ok(WorkspaceRelocationResult::Cancelled { data }) => (data, None),
            Err(error) => {
                self.error = Some(error);
                cx.notify();
                return;
            }
        };
        let snapshot = axlauncher_core::desktop::bootstrap::finish_relocation(
            &mut self.lifecycle.borrow_mut(),
            data,
            notice,
        );
        let startup = crate::Startup::from_snapshot(snapshot);
        crate::open_main_window(cx, startup, &self.lifecycle, &self.flush_logs);
        window.remove_window();
    }

    fn cancel(&mut self, cx: &mut Context<'_, Self>) {
        self.cancel.store(true, Ordering::Release);
        cx.notify();
    }

    fn phase(&self) -> &'static str {
        if self.client.is_cleanup() {
            return "workspace-relocation.cleanup";
        }
        if self.cancel.load(Ordering::Acquire) {
            return "workspace-relocation.cancelling";
        }
        match self.progress.as_ref().map(|progress| progress.phase) {
            None => "workspace-relocation.preparing",
            Some(WorkspaceRelocationPhase::Scanning) => "workspace-relocation.scanning",
            Some(WorkspaceRelocationPhase::Copying) => "workspace-relocation.copying",
            Some(WorkspaceRelocationPhase::Verifying) => "workspace-relocation.verifying",
            Some(WorkspaceRelocationPhase::Publishing) => "workspace-relocation.publishing",
        }
    }
}

impl Render for RelocationView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let title = tr(cx, "workspace-relocation.title");
        let destination = self.client.destination().display().to_string();
        v_flex()
            .size_full()
            .p_6()
            .gap_3()
            .bg(cx.theme().background)
            .child(Label::new(title).text_lg())
            .child(
                Label::new(destination)
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(self.status(cx))
            .child(self.controls(cx))
    }
}

impl RelocationView {
    fn status(&self, cx: &App) -> axlauncher_ui::AnyElement {
        if let Some(error) = &self.error {
            let busy = error
                .is_busy()
                .then(|| Label::new(tr(cx, "workspace-relocation.busy")).text_sm());
            return v_flex()
                .gap_2()
                .child(
                    Label::new(error.to_string())
                        .text_sm()
                        .text_color(cx.theme().danger),
                )
                .children(busy)
                .into_any_element();
        }
        let phase = tr(cx, self.phase());
        let (current, total) = self.progress.as_ref().map_or((0, 0), |progress| {
            (progress.bytes_done, progress.bytes_total)
        });
        let counts = self
            .progress
            .as_ref()
            .map(|progress| Label::new(progress_counts(progress, cx)).text_xs());
        v_flex()
            .gap_2()
            .child(Label::new(phase).text_sm())
            .child(
                Progress::new("workspace-relocation-progress")
                    .accessibility_label(phase)
                    .loading(total == 0)
                    .value(percent(current, total)),
            )
            .children(counts)
            .into_any_element()
    }

    fn controls(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        h_flex()
            .justify_end()
            .gap_2()
            .mt_auto()
            .when(self.error.is_some(), |row| {
                row.child(
                    Button::new("workspace-relocation-keep-current")
                        .label(tr(cx, "workspace-relocation.keep-current"))
                        .on_click(cx.listener(|view, _, window, cx| view.start(true, window, cx))),
                )
                .child(
                    Button::new("workspace-relocation-retry")
                        .primary()
                        .label(tr(cx, "workspace-relocation.retry"))
                        .on_click(cx.listener(|view, _, window, cx| view.start(false, window, cx))),
                )
            })
            .when(self.error.is_none() && !self.client.is_cleanup(), |row| {
                row.child(
                    Button::new("workspace-relocation-cancel")
                        .label(tr(cx, "workspace-relocation.cancel"))
                        .disabled(self.cancel.load(Ordering::Acquire))
                        .on_click(cx.listener(|view, _, _, cx| view.cancel(cx))),
                )
            })
    }
}

fn percent(current: u64, total: u64) -> f32 {
    if total == 0 {
        0.
    } else {
        100. * current as f32 / total as f32
    }
}

fn progress_counts(progress: &WorkspaceRelocationProgress, cx: &App) -> String {
    let key = if progress.files_total == 0 {
        "workspace-relocation.scanned"
    } else {
        "workspace-relocation.counts"
    };
    interpolate(
        tr(cx, key),
        &[
            ("files", &progress.files_done.to_string()),
            ("total-files", &progress.files_total.to_string()),
            ("bytes", &progress.bytes_done.to_string()),
            ("total-bytes", &progress.bytes_total.to_string()),
        ],
    )
}
