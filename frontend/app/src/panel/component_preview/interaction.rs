// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    Anchor, App, Checkbox, ConfirmationKind, Context, IconName, IntoElement, Label,
    NotificationType, Placement, ProgressState, QuietMenuItem, WeakEntity, Window, WindowExt,
    filter_button, h_flex, open_quiet_confirmation, open_quiet_dialog, quiet_dropdown,
    quiet_popover, quiet_progress, quiet_toast, secondary_button, square_icon_button, v_flex,
};

use super::{ComponentPreview, preview_group, tr};

const SORT_FIELDS: [&str; 4] = [
    "component-preview.last-played",
    "component-preview.name",
    "component-preview.created-at",
    "component-preview.play-time",
];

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
                        .child(quiet_popover(
                            "preview-popover",
                            filter_button("preview-popover-trigger", IconName::ChevronDown, cx)
                                .label(filter),
                            false,
                            cx,
                            Checkbox::new("preview-popup-snapshots")
                                .label(tr(cx, "component-preview.show-snapshots"))
                                .checked(self.show_snapshots)
                                .on_click(cx.listener(|view, checked, _, cx| {
                                    view.show_snapshots = *checked;
                                    cx.notify();
                                })),
                        ))
                        .child(self.render_menu(false, cx))
                        .child(render_context_menu(cx))
                        .child(self.render_menu(true, cx))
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

    fn render_menu(&self, disabled: bool, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let label = if disabled {
            "component-preview.disabled"
        } else {
            "discover.sort.label"
        };
        let id = if disabled {
            "preview-menu-disabled"
        } else {
            "preview-menu"
        };
        let selected_field = self.sort_field;
        let sorted = self.descending_sort;
        let view = cx.weak_entity();
        quiet_dropdown(
            filter_button(id, IconName::ChevronDown, cx).label(tr(cx, label)),
            Anchor::TopLeft,
            disabled,
            move |menu, _, cx| build_preview_sort_menu(menu, selected_field, sorted, &view, cx),
        )
    }

    fn select_sort_field(&mut self, field: usize, cx: &mut Context<'_, Self>) {
        self.sort_field = field;
        cx.notify();
    }

    fn select_preview_sort(&mut self, descending: bool, cx: &mut Context<'_, Self>) {
        self.descending_sort = descending;
        cx.notify();
    }
}

fn build_preview_sort_menu(
    mut menu: axlauncher_ui::QuietMenu,
    selected_field: usize,
    sorted: bool,
    view: &WeakEntity<ComponentPreview>,
    cx: &App,
) -> axlauncher_ui::QuietMenu {
    menu = menu.section(tr(cx, "discover.sort.label"));
    for (index, key) in SORT_FIELDS.into_iter().enumerate() {
        menu = menu.item(preview_field_item(
            tr(cx, key),
            selected_field == index,
            index,
            view.clone(),
        ));
    }
    menu.separator()
        .section(tr(cx, "component-preview.order"))
        .item(preview_order_item(
            tr(cx, "component-preview.sort"),
            IconName::SortDescending,
            sorted,
            true,
            view.clone(),
        ))
        .item(preview_order_item(
            tr(cx, "component-preview.ascending"),
            IconName::SortAscending,
            sorted,
            false,
            view.clone(),
        ))
        .item(QuietMenuItem::new(tr(cx, "component-preview.disabled")).disabled(true))
}

fn preview_field_item(
    label: &'static str,
    checked: bool,
    index: usize,
    view: WeakEntity<ComponentPreview>,
) -> QuietMenuItem {
    QuietMenuItem::new(label)
        .checked(checked)
        .on_click(move |_, cx| {
            if let Some(view) = view.upgrade() {
                view.update(cx, |view, cx| view.select_sort_field(index, cx));
            }
        })
}

fn preview_order_item(
    label: &'static str,
    icon: IconName,
    sorted: bool,
    descending: bool,
    view: WeakEntity<ComponentPreview>,
) -> QuietMenuItem {
    QuietMenuItem::new(label)
        .icon(icon)
        .checked(sorted == descending)
        .on_click(move |_, cx| {
            if let Some(view) = view.upgrade() {
                view.update(cx, |view, cx| view.select_preview_sort(descending, cx));
            }
        })
}

fn render_context_menu(cx: &App) -> impl IntoElement + use<> {
    quiet_dropdown(
        filter_button("preview-context-menu", IconName::Ellipsis, cx)
            .label(tr(cx, "component-preview.context-menu")),
        Anchor::TopLeft,
        false,
        |menu, _, cx| {
            menu.item(QuietMenuItem::new(tr(cx, "instances.launch")).icon(IconName::Play))
                .item(QuietMenuItem::new(tr(cx, "content-index.reveal")).icon(IconName::Folder))
                .item(
                    QuietMenuItem::new(tr(cx, "component-preview.edit-instance"))
                        .icon(IconName::Settings2),
                )
                .item(
                    QuietMenuItem::new(tr(cx, "component-preview.copy-instance"))
                        .icon(IconName::Copy),
                )
                .separator()
                .item(
                    QuietMenuItem::new(tr(cx, "component-preview.delete-instance"))
                        .icon(IconName::Delete)
                        .danger(true),
                )
        },
    )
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
