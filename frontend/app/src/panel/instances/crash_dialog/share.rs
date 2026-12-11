// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use axlauncher_core::desktop::DesktopRuntime;
use axlauncher_core::desktop::log_share::{self, UploadPreview, UploadRecord};
use axlauncher_ui::{
    App, AppContext, Button, ClipboardItem, DialogFooter, ElementId, Label, NotificationType,
    ParentElement, ScrollableElement, Styled, Window, WindowExt, open_quiet_dialog, primary_button,
    quiet_toast, secondary_button, v_flex,
};

use crate::i18n::{interpolate, tr};

pub(super) fn open_preview(preview: UploadPreview, window: &mut Window, cx: &mut App) {
    let preview = Rc::new(RefCell::new(Some(preview)));
    open_quiet_dialog(window, cx, move |dialog, _, cx| {
        let details = preview
            .borrow()
            .as_ref()
            .map(|preview| preview_details(preview, cx));
        let consent = Rc::clone(&preview);
        let footer = DialogFooter::new()
            .child(
                secondary_button("crash-upload-cancel", false, cx)
                    .label(tr(cx, "crash.cancel"))
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                primary_button("crash-upload-confirm", details.is_none(), cx)
                    .label(tr(cx, "crash.upload-confirm"))
                    .on_click(move |_, window, cx| confirm_upload(&consent, window, cx)),
            );
        dialog
            .title(tr(cx, "crash.upload-title"))
            .child(
                v_flex()
                    .gap_2()
                    .child(Label::new(tr(cx, "log-share.consent")).id("log-share-consent"))
                    .children(details.map(|details| Label::new(details).id("log-share-preview")))
                    .overflow_y_scrollbar()
                    .max_h_96(),
            )
            .footer(footer)
    });
}

fn preview_details(preview: &UploadPreview, cx: &App) -> String {
    let mut lines = preview
        .files()
        .map(|(name, bytes)| {
            interpolate(
                tr(cx, "log-share.file-size"),
                &[("name", name), ("bytes", &bytes.to_string())],
            )
        })
        .collect::<Vec<_>>();
    lines.push(String::new());
    lines.push(tr(cx, "log-share.public-metadata").to_owned());
    lines.extend(preview.metadata().map(|(key, value)| {
        let label = match key {
            "launcher" => tr(cx, "log-share.metadata-launcher"),
            "minecraft" => tr(cx, "log-share.metadata-minecraft"),
            "os" => tr(cx, "log-share.metadata-os"),
            "findings" => tr(cx, "log-share.metadata-findings"),
            _ => key,
        };
        format!("{label} · {value}")
    }));
    let source_label = tr(cx, "log-share.metadata-source");
    let source = preview.source();
    lines.extend(std::iter::once(format!("{source_label} · {source}")));
    let counts = preview.counts();
    lines.push(String::new());
    lines.extend(
        [
            ("crash.redact.tokens", counts.tokens),
            ("crash.redact.paths", counts.user_paths),
            ("crash.redact.ips", counts.ips),
            ("crash.redact.player", counts.player),
        ]
        .map(|(key, count)| format!("{} · {count}", tr(cx, key))),
    );
    <[_]>::join(&lines, "\n")
}

fn confirm_upload(preview: &RefCell<Option<UploadPreview>>, window: &mut Window, cx: &mut App) {
    let Some(preview) = preview.borrow_mut().take() else {
        return;
    };
    window.close_dialog(cx);
    run_request(
        window,
        cx,
        move |runtime| log_share::upload(runtime, preview),
        |result, window, cx| {
            finish_request(result, open_result, window, cx);
        },
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Deletion {
    Idle,
    Pending,
    Deleted,
}

fn open_result(record: UploadRecord, window: &mut Window, cx: &mut App) {
    let deletion = Rc::new(Cell::new(Deletion::Idle));
    open_quiet_dialog(window, cx, move |dialog, _, cx| {
        let url = record.url().to_owned();
        let copy = url.clone();
        let open = url.clone();
        let files = record
            .files()
            .iter()
            .filter(|_| record.requires_file_selection());
        let current = log_share::record(record.id());
        let deleted = deletion.get() == Deletion::Deleted || current.is_none();
        let busy = deletion.get() == Deletion::Pending;
        let record = current.as_ref().unwrap_or(&record);
        let body = v_flex()
            .gap_2()
            .child(Label::new(url).id("log-share-upload-url"))
            .child(Label::new(tr(cx, "log-share.online-analysis")).id("log-share-analysis-label"))
            .children(files.map(|file| insight_button(record, &file.name, deleted || busy, cx)))
            .children(
                (!record.requires_file_selection())
                    .then(|| insight_button(record, "", deleted || busy, cx)),
            )
            .children((!deleted && !record.is_deletable()).then(|| {
                Label::new(tr(cx, "crash.delete-unavailable")).id("log-share-delete-unavailable")
            }))
            .children(deleted.then(|| Label::new(tr(cx, "crash.deleted")).id("log-share-deleted")))
            .overflow_y_scrollbar()
            .max_h_96();
        let footer = DialogFooter::new()
            .child(
                secondary_button("crash-copy-link", deleted, cx)
                    .label(tr(cx, "crash.copy-link"))
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()))
                    }),
            )
            .child(
                secondary_button("crash-open-link", deleted, cx)
                    .label(tr(cx, "crash.open-link"))
                    .on_click(move |_, _, cx| cx.open_url(&open)),
            )
            .child(delete_button(record, &deletion, deleted, cx));
        dialog
            .title(tr(cx, "crash.uploaded-title"))
            .child(body)
            .footer(footer)
    });
}

pub(super) fn open_history(window: &mut Window, cx: &mut App) {
    open_quiet_dialog(window, cx, |dialog, _, cx| {
        let records = log_share::history();
        let empty = records.is_empty();
        let rows = records.into_iter().rev().map(|record| {
            secondary_button(
                ElementId::Name(format!("log-share:{}", record.id().as_str()).into()),
                false,
                cx,
            )
            .label(record.url().to_owned())
            .on_click(move |_, window, cx| open_result(record.clone(), window, cx))
        });
        dialog.title(tr(cx, "log-share.history")).child(
            v_flex()
                .gap_2()
                .children(empty.then(|| Label::new(tr(cx, "log-share.history-empty"))))
                .children(rows)
                .overflow_y_scrollbar()
                .max_h_96(),
        )
    });
}

fn insight_button(record: &UploadRecord, file: &str, deleted: bool, cx: &App) -> Button {
    let record = record.clone();
    let file = file.to_owned();
    let label = if file.is_empty() {
        tr(cx, "log-share.view-insights").to_owned()
    } else {
        file.clone()
    };
    secondary_button(
        ElementId::Name(format!("insight:{file}").into()),
        deleted,
        cx,
    )
    .label(label)
    .on_click(move |_, window, cx| fetch_insights(record.clone(), file.clone(), window, cx))
}

fn fetch_insights(record: UploadRecord, file: String, window: &Window, cx: &App) {
    run_request(
        window,
        cx,
        move |runtime| log_share::insights(runtime, &record, &file),
        |result, window, cx| finish_request(result, open_insights, window, cx),
    );
}

fn open_insights(insights: log_share::Insights, window: &mut Window, cx: &mut App) {
    let body = insights.to_string();
    open_quiet_dialog(window, cx, move |dialog, _, cx| {
        dialog.title(tr(cx, "log-share.online-analysis")).child(
            v_flex()
                .child(Label::new(body.clone()))
                .overflow_y_scrollbar()
                .max_h_96(),
        )
    });
}

fn delete_button(
    record: &UploadRecord,
    deletion: &Rc<Cell<Deletion>>,
    deleted: bool,
    cx: &App,
) -> Button {
    let state = deletion.get();
    let deletion = Rc::clone(deletion);
    let id = record.id().clone();
    let label = if state == Deletion::Pending {
        "log-share.deleting"
    } else {
        "crash.delete-upload"
    };
    secondary_button(
        "crash-delete-upload",
        deleted || !record.is_deletable() || state != Deletion::Idle,
        cx,
    )
    .label(tr(cx, label))
    .on_click(move |_, window, cx| delete_upload(id.clone(), &deletion, window, cx))
}

fn delete_upload(
    id: log_share::LogId,
    deletion: &Rc<Cell<Deletion>>,
    window: &mut Window,
    cx: &mut App,
) {
    if deletion.get() != Deletion::Idle {
        return;
    }
    deletion.set(Deletion::Pending);
    window.refresh();
    let deletion = Rc::downgrade(deletion);
    run_request(
        window,
        cx,
        move |runtime| log_share::delete(runtime, &[id]),
        move |result, window, cx| {
            finish_deletion(&deletion, result, window, cx);
        },
    );
}

fn finish_deletion(
    deletion: &std::rc::Weak<Cell<Deletion>>,
    result: Result<(), String>,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(deletion) = deletion.upgrade() {
        deletion.set(if result.is_ok() {
            Deletion::Deleted
        } else {
            Deletion::Idle
        });
    }
    window.refresh();
    finish_request(
        result,
        |(), window, cx| {
            window.push_notification(
                quiet_toast(NotificationType::Info, tr(cx, "crash.deleted"), cx),
                cx,
            );
        },
        window,
        cx,
    );
}

fn run_request<T: Send + 'static>(
    window: &Window,
    cx: &App,
    request: impl FnOnce(&DesktopRuntime) -> Result<T, String> + Send + 'static,
    completed: impl FnOnce(Result<T, String>, &mut Window, &mut App) + 'static,
) {
    let runtime = super::log_share_runtime(cx);
    let work = cx.background_spawn(async move { request(&runtime) });
    window
        .spawn(cx, async move |cx| {
            let result = work.await;
            if let Err(error) = cx.update(|window, cx| completed(result, window, cx)) {
                tracing::debug!(%error, "Window closed before the LogShare request finished");
            }
        })
        .detach();
}

fn finish_request<T>(
    result: Result<T, String>,
    completed: impl FnOnce(T, &mut Window, &mut App),
    window: &mut Window,
    cx: &mut App,
) {
    match result {
        Ok(result) => completed(result, window, cx),
        Err(error) => window.push_notification(quiet_toast(NotificationType::Error, error, cx), cx),
    }
}

#[cfg(test)]
#[path = "../../../../../../tests/frontend/app/src/panel/instances/crash_dialog/share.rs"]
mod tests;
