// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{cell::RefCell, rc::Rc};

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
                    .child(Label::new(tr(cx, "log-share.consent")))
                    .children(details.map(Label::new))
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
    run_request(window, cx, move || log_share::upload(preview), open_result);
}

fn open_result(record: UploadRecord, window: &mut Window, cx: &mut App) {
    open_quiet_dialog(window, cx, move |dialog, _, cx| {
        let url = record.url().to_owned();
        let copy = url.clone();
        let open = url.clone();
        let files = record
            .files()
            .iter()
            .filter(|_| record.requires_file_selection());
        let body = v_flex()
            .gap_2()
            .child(Label::new(url))
            .child(Label::new(tr(cx, "log-share.online-analysis")))
            .children(files.map(|file| insight_button(&record, &file.name, cx)))
            .children((!record.requires_file_selection()).then(|| insight_button(&record, "", cx)))
            .children(
                (!record.is_deletable()).then(|| Label::new(tr(cx, "crash.delete-unavailable"))),
            )
            .overflow_y_scrollbar()
            .max_h_96();
        let footer = DialogFooter::new()
            .child(
                secondary_button("crash-copy-link", false, cx)
                    .label(tr(cx, "crash.copy-link"))
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()))
                    }),
            )
            .child(
                secondary_button("crash-open-link", false, cx)
                    .label(tr(cx, "crash.open-link"))
                    .on_click(move |_, _, cx| cx.open_url(&open)),
            )
            .child(delete_button(&record, cx));
        dialog
            .title(tr(cx, "crash.uploaded-title"))
            .child(body)
            .footer(footer)
    });
}

fn insight_button(record: &UploadRecord, file: &str, cx: &App) -> Button {
    let record = record.clone();
    let file = file.to_owned();
    let label = if file.is_empty() {
        tr(cx, "log-share.view-insights").to_owned()
    } else {
        file.clone()
    };
    secondary_button(ElementId::Name(format!("insight:{file}").into()), false, cx)
        .label(label)
        .on_click(move |_, window, cx| fetch_insights(record.clone(), file.clone(), window, cx))
}

fn fetch_insights(record: UploadRecord, file: String, window: &Window, cx: &App) {
    run_request(
        window,
        cx,
        move || log_share::insights(&record, &file),
        |insights, window, cx| {
            let body = insights.to_string();
            open_quiet_dialog(window, cx, move |dialog, _, cx| {
                dialog.title(tr(cx, "log-share.online-analysis")).child(
                    v_flex()
                        .child(Label::new(body.clone()))
                        .overflow_y_scrollbar()
                        .max_h_96(),
                )
            });
        },
    );
}

fn delete_button(record: &UploadRecord, cx: &App) -> Button {
    let deletable = record.is_deletable();
    let id = record.id().clone();
    secondary_button("crash-delete-upload", !deletable, cx)
        .label(tr(cx, "crash.delete-upload"))
        .on_click(move |_, window, cx| delete_upload(id.clone(), window, cx))
}

fn delete_upload(id: log_share::LogId, window: &mut Window, cx: &mut App) {
    run_request(
        window,
        cx,
        move || log_share::delete(&[id]),
        |(), window, cx| {
            window.close_dialog(cx);
            window.push_notification(
                quiet_toast(NotificationType::Info, tr(cx, "crash.deleted"), cx),
                cx,
            );
        },
    );
}

fn run_request<T: Send + 'static>(
    window: &Window,
    cx: &App,
    request: impl FnOnce() -> Result<T, String> + Send + 'static,
    completed: impl FnOnce(T, &mut Window, &mut App) + 'static,
) {
    let work = cx.background_spawn(async move { request() });
    window
        .spawn(cx, async move |cx| {
            let result = work.await;
            if let Err(error) =
                cx.update(|window, cx| finish_request(result, completed, window, cx))
            {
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
