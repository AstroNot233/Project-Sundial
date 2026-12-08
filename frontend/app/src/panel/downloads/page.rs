// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Projects the desktop download center into the Downloads page.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use axlauncher_core::desktop::downloads::{
    self, DownloadCenter, DownloadTaskKind, DownloadTasksChanged, NeedsAction, TaskId,
    TaskSnapshot, TaskState,
};
use axlauncher_core::desktop::events::{DesktopEvents, EventScope, EventView};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, App, AsyncApp, BackgroundExecutor, Button, Context, EventEmitter, Label, Render,
    Sizable, Task, WeakEntity, Window, h_flex, v_flex,
};

use crate::event_subscriptions::PanelSubscriptions;
use crate::i18n::tr;

#[path = "task_card.rs"]
mod task_card;
use task_card::TaskCard;

const SAMPLE_INTERVAL: Duration = Duration::from_millis(300);
const MIB: f64 = 1024. * 1024.;

#[derive(Clone, Copy)]
pub(super) enum ManualAction {
    Skip(TaskId),
    Abandon(TaskId),
    ChooseOptions(TaskId),
    Review(TaskId),
    OpenManual(TaskId),
    Retry(TaskId),
}

impl EventEmitter<ManualAction> for DownloadsPanel {}

pub(super) struct DownloadsPanel {
    center: DownloadCenter,
    revision: u64,
    tasks: Vec<TaskSnapshot>,
    sampler: Option<Task<()>>,
    sampled: (Instant, u64),
    speed: f64,
    task_speeds: HashMap<TaskId, f64>,
    visible: bool,
    _subscription: PanelSubscriptions,
}

impl DownloadsPanel {
    pub(super) fn new(events: &DesktopEvents, cx: &mut Context<'_, Self>) -> Self {
        let mut subscription = PanelSubscriptions::new(EventScope::Downloads);
        subscription.subscribe_latest(events, "downloads", Self::changed, cx);
        let center = events.download_center();
        let (revision, tasks) = center.snapshot();
        Self {
            center,
            revision,
            tasks,
            sampler: None,
            sampled: (Instant::now(), 0),
            speed: 0.,
            task_speeds: HashMap::new(),
            visible: false,
            _subscription: subscription,
        }
    }

    pub(super) fn set_visible(&mut self, visible: bool, cx: &mut Context<'_, Self>) {
        self.visible = visible;
        if visible {
            self.refresh(cx);
        } else {
            self.sampler = None;
            self.task_speeds.clear();
            self.speed = 0.;
        }
    }

    fn changed(&mut self, event: &EventView<DownloadTasksChanged>, cx: &mut Context<'_, Self>) {
        if self.visible && event.payload().revision() > self.revision {
            self.refresh(cx);
        }
    }

    fn refresh(&mut self, cx: &mut Context<'_, Self>) {
        (self.revision, self.tasks) = self.center.snapshot();
        if self.sampler.is_none() && self.running() {
            self.start_sampler(cx);
        }
        cx.notify();
    }

    fn start_sampler(&mut self, cx: &mut Context<'_, Self>) {
        self.sampled = (Instant::now(), downloads::bytes_received());
        let executor = cx.background_executor().clone();
        self.sampler =
            Some(cx.spawn(async move |view, cx| Self::sample_until_idle(executor, view, cx).await));
    }

    fn running(&self) -> bool {
        self.tasks
            .iter()
            .any(|task| task.state() == TaskState::Running)
    }

    fn cancel_task(&mut self, id: TaskId, cx: &mut Context<'_, Self>) {
        self.center.cancel(id);
        self.refresh(cx);
    }

    fn clear_finished(
        &mut self,
        _: &axlauncher_ui::ClickEvent,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.center.clear_finished();
        self.refresh(cx);
    }

    fn measure_tasks(&mut self, latest: &[TaskSnapshot], elapsed: f64) {
        let previous: HashMap<_, _> = self
            .tasks
            .iter()
            .map(|task| (task.id(), received(task)))
            .collect();
        self.task_speeds = latest
            .iter()
            .filter(|task| task.state() == TaskState::Running)
            .map(|task| {
                let bytes = received(task);
                let start = previous.get(&task.id()).copied().unwrap_or(bytes);
                (task.id(), rate(start, bytes, elapsed))
            })
            .collect();
    }

    fn sample(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let now = Instant::now();
        let bytes = downloads::bytes_received();
        let elapsed = now.duration_since(self.sampled.0).as_secs_f64();
        let (revision, tasks) = self.center.snapshot();
        self.measure_tasks(&tasks, elapsed);
        (self.revision, self.tasks) = (revision, tasks);
        let running = self.running();
        self.speed = if running && elapsed > 0. {
            bytes.saturating_sub(self.sampled.1) as f64 / elapsed
        } else {
            0.
        };
        self.sampled = (now, bytes);
        if !running {
            self.sampler = None;
        }
        cx.notify();
        running
    }
}

fn rate(start: u64, bytes: u64, elapsed: f64) -> f64 {
    if elapsed > 0. {
        bytes.saturating_sub(start) as f64 / elapsed
    } else {
        0.
    }
}

fn received(task: &TaskSnapshot) -> u64 {
    task.stages().iter().fold(0, |total, stage| {
        total.saturating_add(stage.bytes_received())
    })
}

impl DownloadsPanel {
    async fn sample_until_idle(
        executor: BackgroundExecutor,
        view: WeakEntity<Self>,
        cx: &mut AsyncApp,
    ) {
        while {
            executor.timer(SAMPLE_INTERVAL).await;
            matches!(view.update(cx, Self::sample), Ok(true))
        } {}
    }

    fn toolbar(
        &self,
        has_history: bool,
        cx: &Context<'_, Self>,
    ) -> impl axlauncher_ui::IntoElement + use<> {
        h_flex()
            .justify_between()
            .gap_3()
            .flex_wrap()
            .when(self.running(), |row| {
                row.child(
                    Label::new(format!("{:.2} MiB/s", self.speed / MIB))
                        .text_color(cx.theme().muted_foreground),
                )
            })
            .when(has_history, |row| {
                row.child(
                    Button::new("clear-finished-downloads")
                        .small()
                        .label(tr(cx, "downloads.clear"))
                        .on_click(cx.listener(Self::clear_finished)),
                )
            })
    }
}

impl Render for DownloadsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let has_history = self.tasks.iter().any(|task| task.state().is_finished());
        let muted = cx.theme().muted_foreground;
        v_flex()
            .gap_3()
            .when(self.running() || has_history, |page| {
                page.child(self.toolbar(has_history, cx))
            })
            .when(self.tasks.is_empty(), |page| {
                page.child(Label::new(tr(cx, "downloads.empty")).text_color(muted))
            })
            .children(self.tasks.iter().cloned().map(|task| {
                let speed = self
                    .task_speeds
                    .get(&task.id())
                    .copied()
                    .unwrap_or_default();
                let actions = self.actions(&task, cx);
                TaskCard::new(task, speed, actions)
            }))
    }
}

impl DownloadsPanel {
    fn actions(&self, task: &TaskSnapshot, cx: &Context<'_, Self>) -> Vec<Button> {
        if !task.cancellable() {
            return Vec::new();
        }
        let id = task.id();
        let panel = cx.entity().downgrade();
        let TaskState::NeedsAction(action) = task.state() else {
            return vec![cancel_button(id, panel, cx)];
        };
        let options = task_actions(action, id, task.kind());
        options
            .into_iter()
            .map(|(name, label, action)| manual_button(name, label, action, panel.clone(), cx))
            .collect()
    }
}

fn task_actions(
    action: NeedsAction,
    id: TaskId,
    kind: DownloadTaskKind,
) -> Vec<(&'static str, &'static str, ManualAction)> {
    let mut actions = match action {
        NeedsAction::ChooseOptions { .. } => vec![(
            "choose-options",
            "downloads.choose-options",
            ManualAction::ChooseOptions(id),
        )],
        NeedsAction::Review => vec![("review", "downloads.review", ManualAction::Review(id))],
        NeedsAction::ManualFiles { .. } => vec![(
            "resolve",
            "modpack-attempt.resolve",
            ManualAction::OpenManual(id),
        )],
        NeedsAction::Retry => vec![("retry", "modpacks.retry", ManualAction::Retry(id))],
    };
    if matches!(action, NeedsAction::ManualFiles { .. }) && kind != DownloadTaskKind::ModpackUpgrade
    {
        actions.push(("skip", "downloads.skip", ManualAction::Skip(id)));
    }
    actions.push(("abandon", "downloads.abandon", ManualAction::Abandon(id)));
    actions
}

fn manual_button(
    id: &'static str,
    label: &'static str,
    action: ManualAction,
    panel: WeakEntity<DownloadsPanel>,
    cx: &App,
) -> Button {
    Button::new(id)
        .small()
        .label(tr(cx, label))
        .on_click(move |_, _, cx| {
            if let Some(panel) = panel.upgrade() {
                panel.update(cx, |_, cx| cx.emit(action));
            }
        })
}

fn cancel_button(id: TaskId, panel: WeakEntity<DownloadsPanel>, cx: &App) -> Button {
    Button::new("cancel")
        .small()
        .label(tr(cx, "downloads.cancel"))
        .on_click(move |_, _, cx| {
            if let Some(panel) = panel.upgrade() {
                panel.update(cx, |view, cx| view.cancel_task(id, cx));
            }
        })
}

#[cfg(test)]
#[path = "../../../../../tests/frontend/app/src/panel/downloads/page.rs"]
mod tests;
