// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Live diagnostics and standalone probes through the Core download facade.

use std::path::PathBuf;
use std::time::Duration;

use axlauncher_core::desktop::downloads::{
    DownloadCenter, TaskId,
    debug::{self, ProbeError, ProbeStats},
};
use axlauncher_core::desktop::{bootstrap::DataRoot, settings::DownloadOptions};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, AsyncApp, BackgroundExecutor, Button, ButtonVariants, Context,
    Disableable, Entity, Hsla, Input, InputEvent, InputState, IntoElement, Label, Render, Task,
    WeakEntity, Window, h_flex, v_flex,
};

use crate::i18n::tr;

#[path = "batch.rs"]
mod batch;
#[path = "download_state.rs"]
mod state;

const SAMPLE_INTERVAL: Duration = Duration::from_millis(300);

pub(super) struct DownloadDebug {
    paths: Option<DataRoot>,
    options: DownloadOptions,
    url: Entity<InputState>,
    batch: Entity<batch::BatchDebug>,
    stats: ProbeStats,
    status: ProbeStatus,
    active: Option<TaskId>,
    center: DownloadCenter,
    sampler: Option<Task<()>>,
}

enum ProbeStatus {
    Idle,
    Running,
    Cancelled,
    Complete(PathBuf),
    Failed(String),
}

impl ProbeStatus {
    fn is_running(&self) -> bool {
        matches!(self, Self::Running)
    }

    fn message(&self, cx: &App) -> Option<String> {
        match self {
            Self::Idle => None,
            Self::Running => Some(tr(cx, "download-debug.running").into()),
            Self::Cancelled => Some(tr(cx, "download-debug.cancelled").into()),
            Self::Complete(path) => Some(crate::i18n::interpolate(
                tr(cx, "download-debug.saved"),
                &[("path", &path.display().to_string())],
            )),
            Self::Failed(error) => Some(error.clone()),
        }
    }
}

impl DownloadDebug {
    pub(super) fn new(
        paths: Option<DataRoot>,
        options: DownloadOptions,
        center: DownloadCenter,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let url = cx.new(|cx| InputState::new(window, cx).placeholder("https://…"));
        cx.subscribe(&url, Self::download_probe_event).detach();
        let batch = cx.new(|cx| {
            batch::BatchDebug::new(paths.clone(), options.clone(), center.clone(), window, cx)
        });
        cx.observe(&batch, Self::batch_changed).detach();
        Self {
            paths,
            options,
            url,
            batch,
            stats: debug::stats(),
            status: ProbeStatus::Idle,
            active: None,
            center,
            sampler: None,
        }
    }

    pub(super) fn configure(
        &mut self,
        paths: Option<DataRoot>,
        options: DownloadOptions,
        cx: &mut Context<'_, Self>,
    ) {
        self.batch.update(cx, |batch, cx| {
            batch.configure(paths.clone(), options.clone(), cx);
        });
        let enabled_changed = self.paths.is_some() != paths.is_some();
        self.paths = paths;
        self.options = options;
        if enabled_changed {
            cx.notify();
        }
    }

    fn sample(&mut self) {
        self.stats = debug::stats();
    }
    fn batch_changed(&mut self, batch: Entity<batch::BatchDebug>, cx: &mut Context<'_, Self>) {
        if batch.read(cx).is_running() {
            self.monitor_downloads(cx);
        }
    }

    fn download_probe_event(
        &mut self,
        _: Entity<InputState>,
        event: &InputEvent,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(
            event,
            InputEvent::PressEnter {
                secondary: false,
                shift: false
            }
        ) {
            self.start_download_probe(cx);
        }
    }

    fn monitor_downloads(&mut self, cx: &mut Context<'_, Self>) {
        if self.sampler.is_some() {
            return;
        }
        self.sample();
        let executor = cx.background_executor().clone();
        self.sampler =
            Some(cx.spawn(async move |view, cx| Self::sample_until_idle(executor, view, cx).await));
    }

    fn sample_downloads(&mut self, cx: &mut Context<'_, Self>) -> bool {
        self.sample();
        self.batch.update(cx, batch::BatchDebug::sample);
        let keep_sampling = self.status.is_running() || self.batch.read(cx).is_running();
        if !keep_sampling {
            self.sampler = None;
        }
        cx.notify();
        keep_sampling
    }

    async fn sample_until_idle(
        executor: BackgroundExecutor,
        view: WeakEntity<Self>,
        cx: &mut AsyncApp,
    ) {
        loop {
            executor.timer(SAMPLE_INTERVAL).await;
            match view.update(cx, Self::sample_downloads) {
                Ok(true) => (),
                _ => break,
            }
        }
    }

    fn start_download_probe(&mut self, cx: &mut Context<'_, Self>) {
        if self.status.is_running() {
            return;
        }
        let Some(paths) = self.paths.as_ref() else {
            return;
        };
        let url = self.url.read(cx).value().trim().to_owned();
        if url.is_empty() {
            self.status = ProbeStatus::Failed(tr(cx, "download-debug.url.required").into());
            cx.notify();
            return;
        }
        let (id, transfer) = match debug::probe(
            &self.center,
            paths,
            &self.options,
            tr(cx, "download-debug.start"),
            url,
        ) {
            Ok(probe) => probe,
            Err(error) => {
                self.finish_download_probe(ProbeStatus::Failed(error.to_string()), cx);
                return;
            }
        };
        self.status = ProbeStatus::Running;
        self.active = Some(id);
        self.monitor_downloads(cx);
        let task = cx.background_spawn(async move {
            match transfer() {
                Ok(path) => ProbeStatus::Complete(path),
                Err(ProbeError::Cancelled) => ProbeStatus::Cancelled,
                Err(error) => ProbeStatus::Failed(error.to_string()),
            }
        });
        cx.spawn(async move |view, cx| {
            let status = task.await;
            view.update(cx, |view, cx| view.finish_download_probe(status, cx))
                .unwrap_or_else(
                    |error| tracing::debug!(%error, "Download probe reply outlived the view"),
                );
        })
        .detach();
        cx.notify();
    }

    fn finish_download_probe(&mut self, status: ProbeStatus, cx: &mut Context<'_, Self>) {
        self.active = None;
        self.status = status;
        self.sample();
        cx.notify();
    }

    fn cancel_download_probe(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(id) = self.active {
            self.center.cancel(id);
            cx.notify();
        }
    }

    fn render_stats(&self) -> impl IntoElement + use<> {
        let stats = self.stats;
        h_flex()
            .flex_wrap()
            .gap_4()
            .child(Label::new(stats.protocol()).text_sm())
            .child(
                Label::new(format!(
                    "{} / {} active streams",
                    stats.active_connections(),
                    stats.connection_limit()
                ))
                .text_sm(),
            )
            .child(
                Label::new(format!("{} streams per file", stats.connections_per_file())).text_sm(),
            )
    }

    fn status_color(&self, cx: &App) -> Hsla {
        let muted = cx.theme().muted_foreground;
        match self.status {
            ProbeStatus::Failed(_) => cx.theme().danger,
            ProbeStatus::Complete(_) => cx.theme().success,
            _ => muted,
        }
    }

    fn render_download_probe(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let running = self.status.is_running();
        v_flex()
            .gap_1()
            .child(Label::new(tr(cx, "download-debug.url")).text_sm())
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Input::new(&self.url)
                            .id("download-debug-url")
                            .aria_label(tr(cx, "download-debug.url"))
                            .min_w_0()
                            .flex_1()
                            .disabled(running),
                    )
                    .child(
                        Button::new("start-download-probe")
                            .label(tr(cx, "download-debug.start"))
                            .disabled(running || self.paths.is_none())
                            .on_click(cx.listener(|view, _, _, cx| view.start_download_probe(cx))),
                    )
                    .when(running, |row| {
                        row.child(
                            Button::new("cancel-download-probe")
                                .label(tr(cx, "download-debug.cancel"))
                                .ghost()
                                .disabled(self.active.is_none())
                                .on_click(
                                    cx.listener(|view, _, _, cx| view.cancel_download_probe(cx)),
                                ),
                        )
                    }),
            )
            .into_any_element()
    }
}

impl Render for DownloadDebug {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let status_color = self.status_color(cx);
        v_flex()
            .gap_3()
            .child(self.render_stats())
            .child(self.render_download_probe(cx))
            .when_some(self.status.message(cx), |column, message| {
                column.child(Label::new(message).text_sm().text_color(status_color))
            })
            .child(self.batch.clone())
    }
}
