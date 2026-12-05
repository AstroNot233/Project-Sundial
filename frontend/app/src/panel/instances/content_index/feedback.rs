// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;

use axlauncher_core::desktop::content::{
    BackupOutcome, ContentError, OperationError, ProjectRef, SwitchOutcome,
};
use axlauncher_ui::{App, AsyncWindowContext, Notification, Window, WindowExt};

use crate::i18n::{interpolate, tr};

pub(in crate::panel::instances::content_index) fn warning_text<'a>(
    cx: &App,
    key: &'static str,
    entries: impl Iterator<Item = &'a str>,
) -> Option<String> {
    let items = entries
        .collect::<Vec<_>>()
        .join(tr(cx, "discover.list-separator"));
    (!items.is_empty()).then(|| interpolate(tr(cx, key), &[("items", &items)]))
}

pub(super) fn finish_reveal(result: Result<PathBuf, ContentError>, cx: &mut AsyncWindowContext) {
    let _ = cx.update(|window, cx| match result {
        Ok(path) => cx.reveal_path(&path),
        Err(_) => notify_error(tr(cx, "content-index.reveal-failed"), window, cx),
    });
}

pub(super) fn operation_error(error: OperationError, window: &mut Window, cx: &mut App) {
    let key = match error {
        OperationError::Busy => "content-index.busy",
        OperationError::Running => "content-index.running",
        OperationError::InstanceChanged => "content-index.instance-changed",
        OperationError::Cancelled => "downloads.cancelled",
        OperationError::Stale => "content-cart.stale",
        OperationError::Unresolved => "content-cart.unresolved",
        OperationError::TargetExists => "content-index.target-exists",
        OperationError::Closed | OperationError::Runtime => "content-index.operation-failed",
    };
    notify_error(tr(cx, key), window, cx);
}

pub(super) fn switch_error(outcome: &SwitchOutcome, cx: &App) -> String {
    let key = match outcome {
        SwitchOutcome::ManualOnly => "content-index.manual-only",
        SwitchOutcome::Changed => "content-index.file-changed",
        SwitchOutcome::InUse => "content-index.files-busy",
        SwitchOutcome::TargetExists => "content-index.target-exists",
        SwitchOutcome::DownloadFailed(reason) | SwitchOutcome::Failed(reason) => {
            return interpolate(
                tr(cx, "content-index.operation-error"),
                &[("reason", reason)],
            );
        }
        SwitchOutcome::Replaced(_) => return String::new(),
    };
    tr(cx, key).into()
}

pub(super) fn report_required(projects: &[ProjectRef], window: &mut Window, cx: &mut App) {
    if let Some(message) = warning_text(
        cx,
        "content-index.missing-required",
        projects.iter().map(|project| project.as_str()),
    ) {
        window.push_notification(Notification::warning(message), cx);
    }
}

pub(super) fn report_backup(outcome: &SwitchOutcome, window: &mut Window, cx: &mut App) {
    if let SwitchOutcome::Replaced(BackupOutcome::Kept { file_name }) = outcome {
        let message = interpolate(tr(cx, "content-index.backup-kept"), &[("file", file_name)]);
        window.push_notification(Notification::warning(message), cx);
    }
}

pub(super) fn notify_error(message: impl Into<String>, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::error(message.into()), cx);
}
