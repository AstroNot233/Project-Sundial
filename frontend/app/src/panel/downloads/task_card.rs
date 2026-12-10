// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Displays one download and its planned stages.

use axlauncher_core::desktop::downloads::{
    DownloadTaskKind, NeedsAction, StageKind, StageSnapshot, StageState, TaskSnapshot, TaskState,
};
use axlauncher_core::desktop::installation::InstallPurpose;
use axlauncher_ui as gpui;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, App, Button, ElementId, IntoElement, Label, ProgressState, RenderOnce, Window,
    h_flex, quiet_progress, v_flex,
};

use super::MIB;
use crate::i18n::{interpolate, tr};

#[derive(IntoElement)]
pub(super) struct TaskCard {
    task: TaskSnapshot,
    speed: f64,
    actions: Vec<Button>,
}

impl TaskCard {
    pub(super) fn new(task: TaskSnapshot, speed: f64, actions: Vec<Button>) -> Self {
        Self {
            task,
            speed,
            actions,
        }
    }

    fn status(&self, cx: &App) -> String {
        let key = match self.task.state() {
            TaskState::Running if self.task.cancellable() => "downloads.running",
            TaskState::Running if self.task.cancelling() => "downloads.cancelling",
            TaskState::Running => "downloads.finishing",
            TaskState::Completed => "downloads.completed",
            TaskState::Failed => "downloads.failed",
            TaskState::Cancelled => "downloads.cancelled",
            TaskState::NeedsAction(NeedsAction::Retry) => "downloads.retry",
            TaskState::NeedsAction(NeedsAction::Review) => "downloads.review-status",
            TaskState::NeedsAction(NeedsAction::ChooseOptions { count }) => {
                return interpolate(
                    tr(cx, "downloads.choose-options-status"),
                    &[("count", &count.to_string())],
                );
            }
            TaskState::NeedsAction(NeedsAction::ManualFiles { count }) => {
                return interpolate(tr(cx, "downloads.manual"), &[("count", &count.to_string())]);
            }
        };
        tr(cx, key).to_owned()
    }
}

impl RenderOnce for TaskCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.task.id();
        let muted = cx.theme().muted_foreground;
        let status_color = match self.task.state() {
            TaskState::Failed => cx.theme().danger,
            _ => muted,
        };
        let title = v_flex()
            .min_w_0()
            .flex_1()
            .gap_1()
            .child(Label::new(self.task.label().to_owned()).text_base())
            .child(
                Label::new(tr(cx, kind_key(self.task.kind())))
                    .text_sm()
                    .text_color(muted),
            );
        v_flex()
            .id(ElementId::Name(id.to_string().into()))
            .gap_3()
            .p_3()
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius)
            .child(
                h_flex()
                    .gap_3()
                    .flex_wrap()
                    .justify_between()
                    .child(title)
                    .child(
                        Label::new(self.status(cx))
                            .text_sm()
                            .text_color(status_color),
                    )
                    .when(
                        self.speed > 0. && self.task.state() == TaskState::Running,
                        |row| {
                            row.child(
                                Label::new(format!("{:.2} MiB/s", self.speed / MIB))
                                    .text_sm()
                                    .text_color(muted),
                            )
                        },
                    )
                    .children(self.actions),
            )
            .children(
                self.task
                    .stages()
                    .iter()
                    .copied()
                    .map(|stage| render_stage(stage, cx)),
            )
    }
}

fn render_stage(stage: StageSnapshot, cx: &App) -> impl IntoElement + use<> {
    let label = tr(cx, stage_key(stage.kind()));
    let total = stage.files_expected();
    let processed = stage.files_done().saturating_add(stage.files_failed());
    let received = stage.bytes_received();
    let expected = stage.bytes_expected();
    let status = match stage.state() {
        StageState::Pending => "downloads.stage.pending",
        StageState::Running => "downloads.running",
        StageState::Done => "downloads.completed",
        StageState::Skipped => "downloads.stage.skipped",
        StageState::Failed => "downloads.failed",
    };
    let muted = cx.theme().muted_foreground;
    let files = (total > 0).then(|| {
        interpolate(
            tr(cx, "downloads.files"),
            &[
                ("done", &processed.to_string()),
                ("total", &total.to_string()),
            ],
        )
    });
    let bytes = (received > 0).then(|| byte_label(received, expected));
    v_flex()
        .id(ElementId::named_usize(
            "download-stage",
            stage.kind() as usize,
        ))
        .gap_1()
        .child(
            h_flex()
                .justify_between()
                .gap_2()
                .child(Label::new(label).text_sm().text_color(muted))
                .child(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .children(bytes.map(|text| Label::new(text).text_sm().text_color(muted)))
                        .children(files.map(|text| Label::new(text).text_sm().text_color(muted)))
                        .child(Label::new(tr(cx, status)).text_sm().text_color(muted)),
                ),
        )
        .children(
            stage_progress(stage).map(|state| quiet_progress("stage-progress", label, state, cx)),
        )
}

fn stage_progress(stage: StageSnapshot) -> Option<ProgressState> {
    let ratio = if stage.bytes_expected() > 0 {
        Some(100. * stage.bytes_received() as f32 / stage.bytes_expected() as f32)
    } else if stage.files_expected() > 0 {
        let processed = stage.files_done().saturating_add(stage.files_failed());
        Some(100. * processed as f32 / stage.files_expected() as f32)
    } else {
        None
    };
    match stage.state() {
        StageState::Pending | StageState::Skipped => None,
        StageState::Running => {
            Some(ratio.map_or(ProgressState::Indeterminate, ProgressState::Determinate))
        }
        StageState::Done => Some(ProgressState::Success),
        StageState::Failed => Some(ProgressState::Error(ratio)),
    }
}

fn byte_label(received: u64, expected: u64) -> String {
    if expected == 0 {
        format!("{:.2} MiB", received as f64 / MIB)
    } else {
        format!(
            "{:.2} / {:.2} MiB",
            received as f64 / MIB,
            expected as f64 / MIB
        )
    }
}

fn stage_key(stage: StageKind) -> &'static str {
    match stage {
        StageKind::ResolvePack => "downloads.stage.resolve-pack",
        StageKind::PackArchive => "downloads.stage.pack-archive",
        StageKind::PackFiles => "downloads.stage.pack-files",
        StageKind::ManualFiles => "downloads.stage.manual-files",
        StageKind::Overrides => "downloads.stage.overrides",
        StageKind::GameMetadata => "downloads.stage.game-metadata",
        StageKind::LoaderInstaller => "downloads.stage.loader-installer",
        StageKind::GameFiles => "downloads.stage.game-files",
        StageKind::JavaRuntime => "downloads.stage.java",
        StageKind::LoaderProcessors => "downloads.stage.processors",
        StageKind::ContentFiles => "downloads.stage.content",
        StageKind::Publish => "downloads.stage.publish",
    }
}

fn kind_key(kind: DownloadTaskKind) -> &'static str {
    match kind {
        DownloadTaskKind::Install { purpose } => match purpose {
            InstallPurpose::Profile | InstallPurpose::GamePreparation => "downloads.kind.install",
            InstallPurpose::Repair => "downloads.kind.repair",
            InstallPurpose::NewInstance => "downloads.kind.new-instance",
            InstallPurpose::JavaRuntime => "downloads.stage.java",
        },
        DownloadTaskKind::Modpack => "downloads.kind.modpack",
        DownloadTaskKind::ModpackUpgrade => "downloads.kind.modpack-upgrade",
        DownloadTaskKind::ContentSwitch => "downloads.kind.switch",
        DownloadTaskKind::ContentInstall => "downloads.kind.content-install",
        DownloadTaskKind::ContentUpgrade => "downloads.kind.upgrade",
        DownloadTaskKind::CatalogFile => "downloads.kind.catalog",
        DownloadTaskKind::Diagnostic => "downloads.kind.diagnostic",
    }
}

#[cfg(test)]
#[path = "../../../../../tests/frontend/app/src/panel/downloads/task_card.rs"]
mod tests;
