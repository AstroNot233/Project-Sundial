// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Live download diagnostics and a standalone transfer through the shared engine.

use std::path::PathBuf;
use std::time::Duration;

use axlauncher_core::desktop::downloads::{
    self, Cancellation, DownloadCenter, DownloadTaskKind, StageKind, TaskId, TaskOutcome,
};
use axlauncher_core::desktop::settings::DownloadOptions;
use axlauncher_core::download_spi::{DownloadJob, FileDownloader, TransferStats};
use axlauncher_core::network_spi::DownloadProtocol;
use axlauncher_core::storage::{DataDir, DataPath};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, AsyncApp, BackgroundExecutor, Button, ButtonVariants, Context,
    Disableable, Entity, Hsla, Input, InputEvent, InputState, IntoElement, Label, Render, Task,
    WeakEntity, Window, h_flex, v_flex,
};

use crate::i18n::tr;

#[path = "diagnostics/batch.rs"]
mod batch;
#[path = "diagnostics/state.rs"]
mod state;

const SAMPLE_INTERVAL: Duration = Duration::from_millis(300);

pub(super) struct DownloadDebug {
    paths: Option<DataDir>,
    options: DownloadOptions,
    url: Entity<InputState>,
    batch: Entity<batch::BatchDebug>,
    stats: TransferStats,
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
        paths: Option<DataDir>,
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
            stats: downloads::stats(),
            status: ProbeStatus::Idle,
            active: None,
            center,
            sampler: None,
        }
    }

    pub(super) fn configure(
        &mut self,
        paths: Option<DataDir>,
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
        self.stats = downloads::stats();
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
        let destination = paths.path(DataPath::DownloadProbe).to_owned();
        let url = self.url.read(cx).value().trim().to_owned();
        if url.is_empty() {
            self.status = ProbeStatus::Failed(tr(cx, "download-debug.url.required").into());
            cx.notify();
            return;
        }
        let owner = match self.center.begin(
            DownloadTaskKind::Diagnostic,
            tr(cx, "download-debug.start"),
            &[StageKind::ContentFiles],
        ) {
            Ok(owner) => owner,
            Err(error) => {
                self.finish_download_probe(ProbeStatus::Failed(error.to_string()), cx);
                return;
            }
        };
        let stage = owner.stages().stage(StageKind::ContentFiles);
        stage.start();
        stage.set_expected(1, 0);
        let downloader = stage.downloader(&self.options, paths);
        self.status = ProbeStatus::Running;
        self.active = Some(owner.id());
        self.monitor_downloads(cx);
        let task = cx.background_spawn(async move {
            let status = run_probe(url, destination, downloader, owner.cancellation());
            let outcome = match status {
                ProbeStatus::Complete(_) => TaskOutcome::Completed,
                ProbeStatus::Cancelled => TaskOutcome::Cancelled,
                _ => TaskOutcome::Failed,
            };
            owner.finish(outcome);
            status
        });
        cx.spawn(async move |view, cx| {
            let status = task.await;
            let _ = view.update(cx, |view, cx| view.finish_download_probe(status, cx));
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
            .child(Label::new(protocol_label(stats.protocol)).text_sm())
            .child(
                Label::new(format!(
                    "{} / {} active streams",
                    stats.active_connections, stats.connection_limit
                ))
                .text_sm(),
            )
            .child(Label::new(format!("{} streams per file", stats.connections_per_file)).text_sm())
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

fn protocol_label(protocol: DownloadProtocol) -> &'static str {
    match protocol {
        DownloadProtocol::Http2 => "HTTP/2",
        DownloadProtocol::Http1 => "HTTP/1.1",
        DownloadProtocol::Automatic => "Automatic HTTP",
    }
}

fn run_probe(
    url: String,
    destination: PathBuf,
    downloader: impl FileDownloader,
    cancel: Cancellation,
) -> ProbeStatus {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            return ProbeStatus::Failed(format!("Cannot start the download runtime: {error}"));
        }
    };
    runtime.block_on(async {
        let job = DownloadJob {
            sources: &[&url],
            destination: &destination,
            sha1: None,
            sha1_alternatives: &[],
            size: None,
            mode: axlauncher_core::download_spi::DownloadMode::Standalone,
        };
        tokio::select! {
            biased;
            () = cancel.cancelled() => ProbeStatus::Cancelled,
            result = downloader.download(job, None) => match result {
                Ok(()) => ProbeStatus::Complete(destination.clone()),
                Err(error) => ProbeStatus::Failed(error.to_string()),
            },
        }
    })
}

#[cfg(test)]
#[path = "../../../../../tests/apps/frontend/src/panel/downloads/diagnostics.rs"]
mod tests;
