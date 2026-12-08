// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    App, ConfirmationKind, Context, IconName, IntoElement, Label, NotificationType, Placement,
    ProgressState, Window, WindowExt, filter_button, h_flex, open_quiet_confirmation,
    open_quiet_dialog, quiet_progress, quiet_toast, secondary_button, square_icon_button, v_flex,
};

use super::{ComponentPreview, menus, preview_group, tr};

impl ComponentPreview {
    pub(super) fn render_interactions(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let filter = tr(cx, "component-preview.filter");
        preview_group("component-preview.interactions", cx).child(
            v_flex()
                .gap_4()
                .child(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            self.render_filter_dropdown(
                                filter_button("preview-popover-trigger", IconName::ChevronDown, cx)
                                    .label(filter),
                                cx,
                            ),
                        )
                        .child(self.render_sort_dropdown(
                            "preview-menu",
                            IconName::ChevronDown,
                            tr(cx, "discover.sort.label"),
                            false,
                            cx,
                        ))
                        .child(menus::render_context_menu(cx))
                        .child(
                            self.render_instance_picker(
                                filter_button("preview-instance-picker", IconName::ChevronDown, cx)
                                    .label(tr(cx, "component-preview.glass")),
                                cx,
                            ),
                        )
                        .child(self.render_sort_dropdown(
                            "preview-menu-disabled",
                            IconName::ChevronDown,
                            tr(cx, "component-preview.disabled"),
                            true,
                            cx,
                        ))
                        .child(
                            square_icon_button(
                                "preview-tooltip",
                                IconName::Info,
                                filter,
                                false,
                                cx,
                            )
                            .tooltip_placement(Placement::Right),
                        ),
                )
                .child(render_feedback_triggers(cx))
                .child(render_progress(cx)),
        )
    }
}

fn render_feedback_triggers(cx: &App) -> impl IntoElement + use<> {
    h_flex()
        .gap_2()
        .flex_wrap()
        .child(
            secondary_button("preview-dialog", false, cx)
                .label(tr(cx, "component-preview.dialog"))
                .on_click(|_, window, cx| {
                    open_quiet_dialog(window, cx, |dialog, _, cx| {
                        dialog
                            .title(tr(cx, "component-preview.dialog-title"))
                            .child(Label::new(tr(cx, "component-preview.dialog-summary")))
                    });
                }),
        )
        .child(
            secondary_button("preview-confirmation", false, cx)
                .label(tr(cx, "component-preview.confirmation"))
                .on_click(|_, window, cx| {
                    open_quiet_confirmation(
                        window,
                        cx,
                        ConfirmationKind::Destructive,
                        tr(cx, "component-preview.confirmation-title"),
                        tr(cx, "component-preview.confirmation-summary"),
                        (
                            tr(cx, "content-index.cancel"),
                            tr(cx, "component-preview.confirm"),
                        ),
                        |window, cx| {
                            show_toast(NotificationType::Success, "downloads.completed", window, cx)
                        },
                    );
                }),
        )
        .child(
            secondary_button("preview-toast", false, cx)
                .label(tr(cx, "component-preview.toast"))
                .on_click(|_, window, cx| {
                    show_toast(NotificationType::Error, "downloads.failed", window, cx)
                }),
        )
}

fn show_toast(kind: NotificationType, label: &'static str, window: &mut Window, cx: &mut App) {
    window.push_notification(quiet_toast(kind, tr(cx, label), cx), cx);
}

fn render_progress(cx: &App) -> impl IntoElement + use<> {
    let examples = [
        (
            "transfer",
            "component-preview.progress-transfer",
            ProgressState::Determinate(64.),
        ),
        (
            "loading",
            "component-preview.progress-loading",
            ProgressState::Indeterminate,
        ),
        ("complete", "downloads.completed", ProgressState::Success),
        (
            "failed",
            "downloads.failed",
            ProgressState::Error(Some(58.)),
        ),
    ];
    v_flex().gap_3().children(examples.map(|(id, key, state)| {
        let label = tr(cx, key);
        v_flex()
            .id(id)
            .gap_2()
            .child(Label::new(label).text_sm())
            .child(quiet_progress("bar", label, state, cx))
    }))
}
