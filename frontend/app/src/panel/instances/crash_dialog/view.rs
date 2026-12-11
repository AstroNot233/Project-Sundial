// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{share, terminal_title_key};
use crate::i18n::{interpolate, tr};
use axlauncher_core::desktop::diagnostics::{self, Finding, RunReport};
use axlauncher_core::desktop::launching::GameTermination;
use axlauncher_ui::{
    App, AppContext, AsyncApp, DialogFooter, ElementId, InteractiveElement, Label,
    NotificationType, ParentElement, ScrollableElement, Styled, Window, WindowExt,
    open_quiet_dialog, primary_button, quiet_toast, secondary_button, v_flex,
};
use std::fmt::Display;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

pub(super) fn open(report: Arc<RunReport>, window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    open_quiet_dialog(window, cx, move |dialog, _, cx| {
        let title = terminal_title(report.termination(), cx);
        let content = findings(&report, cx);
        let footer = crash_footer(Arc::clone(&report), handle, cx);
        dialog
            .title(title)
            .child(content)
            .child(
                secondary_button("crash-upload-history", false, cx)
                    .label(tr(cx, "log-share.history"))
                    .on_click(|_, window, cx| share::open_history(window, cx)),
            )
            .footer(footer)
    });
}

fn crash_footer(
    report: Arc<RunReport>,
    handle: axlauncher_ui::AnyWindowHandle,
    cx: &App,
) -> DialogFooter {
    let log_path = report.console_log().to_path_buf();
    DialogFooter::new()
        .child(
            secondary_button("crash-open-log", false, cx)
                .label(tr(cx, "crash.open-log"))
                .on_click(move |_, _, cx| cx.open_with_system(&log_path)),
        )
        .child(upload_button(Arc::clone(&report), handle, cx))
        .child(export_button(report, handle, cx))
}

fn upload_button(
    report: Arc<RunReport>,
    handle: axlauncher_ui::AnyWindowHandle,
    cx: &App,
) -> axlauncher_ui::Button {
    secondary_button("crash-upload", false, cx)
        .label(tr(cx, "crash.upload"))
        .on_click(move |_, _, cx| start_upload(Arc::clone(&report), handle, cx))
}

fn start_upload(report: Arc<RunReport>, handle: axlauncher_ui::AnyWindowHandle, cx: &mut App) {
    let runtime = super::log_share_runtime(cx);
    let task = cx.background_spawn(async move {
        axlauncher_core::desktop::log_share::prepare(&runtime, &report)
    });
    cx.spawn(async move |cx| {
        let result = task.await;
        if let Err(error) = cx.update_window(handle, move |_, window, cx| {
            show_upload_preview(result, window, cx)
        }) {
            tracing::debug!(%error, "crash dialog window closed before upload preview arrived");
        }
    })
    .detach();
}

fn show_upload_preview(
    result: Result<axlauncher_core::desktop::log_share::UploadPreview, String>,
    window: &mut Window,
    cx: &mut App,
) {
    match result {
        Ok(preview) => share::open_preview(preview, window, cx),
        Err(error) => window.push_notification(quiet_toast(NotificationType::Error, error, cx), cx),
    }
}

fn export_button(
    report: Arc<RunReport>,
    handle: axlauncher_ui::AnyWindowHandle,
    cx: &App,
) -> axlauncher_ui::Button {
    primary_button("crash-export", false, cx)
        .label(tr(cx, "crash.export"))
        .on_click(move |_, _, cx| choose_export_path(Arc::clone(&report), handle, cx))
}

fn choose_export_path(
    report: Arc<RunReport>,
    handle: axlauncher_ui::AnyWindowHandle,
    cx: &mut App,
) {
    let Some(directory) = report.console_log().parent() else {
        return;
    };
    let selection = cx.prompt_for_new_path(directory, Some(diagnostics::EXPORT_FILENAME));
    cx.spawn(async move |cx| {
        let result = export_after_selection(selection, report, cx).await;
        if let Some(result) = result {
            notify_export_result(handle, result, cx);
        }
    })
    .detach();
}

async fn export_after_selection<F, PromptError, SelectionError>(
    selection: F,
    report: Arc<RunReport>,
    cx: &mut AsyncApp,
) -> Option<Result<(), String>>
where
    F: Future<Output = Result<Result<Option<PathBuf>, SelectionError>, PromptError>>,
    PromptError: Display,
    SelectionError: Display,
{
    let destination = match selection.await {
        Ok(Ok(Some(destination))) => destination,
        Ok(Ok(None)) => return None,
        Ok(Err(error)) => return Some(Err(error.to_string())),
        Err(error) => return Some(Err(error.to_string())),
    };
    Some(
        cx.background_spawn(async move {
            axlauncher_core::desktop::diagnostics::export(&report, &destination)
        })
        .await,
    )
}

fn notify_export_result(
    handle: axlauncher_ui::AnyWindowHandle,
    result: Result<(), String>,
    cx: &mut AsyncApp,
) {
    if let Err(error) = cx.update_window(handle, move |_, window, cx| {
        let (kind, message) = match result {
            Ok(()) => (NotificationType::Info, tr(cx, "crash.exported").to_owned()),
            Err(error) => (NotificationType::Error, error),
        };
        window.push_notification(quiet_toast(kind, message, cx), cx);
    }) {
        tracing::debug!(%error, "crash dialog window closed before diagnostics export completed");
    }
}

fn findings(report: &RunReport, cx: &App) -> impl axlauncher_ui::IntoElement {
    let mut content = v_flex().gap_2();
    if let Some(primary) = &report.analysis().primary {
        content = content.child(render_finding(primary, true, cx));
    } else {
        content = append_unrecognized(content, report, cx);
    }
    for finding in &report.analysis().secondary {
        content = content.child(render_finding(finding, false, cx));
    }
    content
        .children(diagnostic_lines(
            "crash-notice",
            report.notices().iter().cloned(),
        ))
        .overflow_y_scrollbar()
        .max_h_96()
}

fn render_finding(finding: &Finding, primary: bool, cx: &App) -> impl axlauncher_ui::IntoElement {
    let evidence = finding
        .evidence
        .iter()
        .map(|item| format!("{:?}:{}  {}", item.source, item.line, item.text));
    let mods = (!finding.mods.is_empty()).then(|| {
        interpolate(
            tr(cx, "crash.involved-mods"),
            &[("mods", &<[_]>::join(&finding.mods, ", "))],
        )
    });
    finding_section(
        finding.id,
        finding.title_key,
        finding.body_key,
        &finding.actions,
        evidence,
        primary,
        cx,
    )
    .children(mods.map(|label| Label::new(label).id("crash-involved-mods").text_sm()))
}

fn append_unrecognized(
    mut content: axlauncher_ui::Div,
    report: &RunReport,
    cx: &App,
) -> axlauncher_ui::Div {
    content = content.child(Label::new(tr(cx, "crash.unrecognized")));
    let Some(unrecognized) = &report.analysis().unrecognized else {
        return content;
    };
    content
        .children(unrecognized.terminal_exception.iter().map(|text| {
            Label::new(text.clone())
                .id("crash-terminal-exception")
                .text_sm()
        }))
        .children(diagnostic_lines(
            "crash-suspected-mod",
            unrecognized.suspected_mods.iter().cloned(),
        ))
}

fn finding_section(
    id: &'static str,
    title_key: &'static str,
    body_key: &'static str,
    actions: &[String],
    evidence: impl Iterator<Item = String>,
    primary: bool,
    cx: &App,
) -> axlauncher_ui::Stateful<axlauncher_ui::Div> {
    let title = Label::new(tr(cx, title_key)).id("crash-finding-title");
    let title = if primary { title.text_lg() } else { title };
    v_flex()
        .id(id)
        .gap_2()
        .child(title)
        .child(Label::new(tr(cx, body_key)).id("crash-finding-body"))
        .children(diagnostic_lines(
            "crash-action",
            actions.iter().filter_map(|action| action_label(action, cx)),
        ))
        .children(diagnostic_lines("crash-evidence", evidence))
}

fn diagnostic_lines(
    kind: &'static str,
    lines: impl Iterator<Item = String>,
) -> impl Iterator<Item = Label> {
    // Each report's lines keep their order for the lifetime of the dialog.
    lines.enumerate().map(move |(index, text)| {
        Label::new(text)
            .id(ElementId::named_usize(kind, index))
            .text_sm()
    })
}

fn action_label(action: &str, cx: &App) -> Option<String> {
    let key = match action {
        "raise-memory" => "crash.action.raise-memory",
        "review-memory" => "crash.action.review-memory",
        "change-java" => "crash.action.change-java",
        "review-mods" => "crash.action.review-mods",
        "repair-installation" => "crash.action.repair-installation",
        "update-driver" => "crash.action.update-driver",
        "review-world" => "crash.action.review-world",
        "none" => return None,
        _ => return None,
    };
    Some(tr(cx, key).to_owned())
}

fn terminal_title(termination: GameTermination, cx: &App) -> &'static str {
    tr(cx, terminal_title_key(termination))
}

#[cfg(test)]
#[path = "../../../../../../tests/frontend/app/src/panel/instances/crash_dialog/view.rs"]
mod tests;
