// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{rc::Rc, sync::Arc};

use axlauncher_core::desktop::content::{
    ContentStage, RefreshError, RefreshMode, RefreshOutcome, RemoteCoverage,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Axis, Button, ButtonVariants, Checkbox, Context, Disableable,
    GroupBox, IntoElement, Label, ListSizingBehavior, Render, ScrollableMask, Scrollbar,
    ScrollbarMode, Select, Sizable, Window, div, h_flex, rems, uniform_list, v_flex,
};

use crate::i18n::{interpolate, tr};

use super::{ContentIndexDebug, OpenContentProject, PanelError};

mod rows;
use rows::{COLUMNS, RowAction, RowHandler, cell, checkbox_slot, row};

impl Render for ContentIndexDebug {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        GroupBox::new()
            .id("content-index-debug")
            .title(
                Label::new(tr(
                    cx,
                    if self.debug_surface {
                        "content-index.title"
                    } else {
                        "instances.content"
                    },
                ))
                .text_sm()
                .text_color(cx.theme().muted_foreground),
            )
            .child(
                v_flex()
                    .gap_3()
                    .child(self.toolbar(cx))
                    .child(self.management_toolbar(cx))
                    .when(self.debug_surface, |column| {
                        column.child(self.cart_entry(cx))
                    })
                    .child(
                        div()
                            .debug_selector(|| "content-index-status".into())
                            .flex_shrink_0()
                            .child(self.status(cx)),
                    )
                    .children(self.table(cx)),
            )
    }
}

impl ContentIndexDebug {
    fn toolbar(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let label = tr(cx, "content-index.instance");
        h_flex()
            .debug_selector(|| "content-index-toolbar".into())
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .gap_2()
            .when(self.debug_surface, |row| {
                row.child(Label::new(label).text_sm()).child(
                    Select::new(&self.picker)
                        .id("content-index-instance")
                        .accessibility_label(label)
                        .small()
                        .w_48()
                        .min_w_0(),
                )
            })
            .child(
                Button::new("content-index-refresh")
                    .debug_selector(|| "content-index-refresh-button".into())
                    .label(tr(cx, "content-index.refresh"))
                    .small()
                    .disabled(self.disabled() || self.active.is_some() || self.working)
                    .on_click(
                        cx.listener(|panel, _, _, cx| panel.refresh(RefreshMode::Normal, cx)),
                    ),
            )
            .child(
                Button::new("content-index-revalidate")
                    .debug_selector(|| "content-index-revalidate-button".into())
                    .label(tr(cx, "content-index.revalidate"))
                    .outline()
                    .small()
                    .disabled(self.disabled() || self.active.is_some() || self.working)
                    .on_click(
                        cx.listener(|panel, _, _, cx| panel.refresh(RefreshMode::Revalidate, cx)),
                    ),
            )
    }

    fn management_toolbar(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let blocked = self.mutation_disabled();
        h_flex()
            .debug_selector(|| "content-index-management-toolbar".into())
            .w_full()
            .min_w_0()
            .gap_2()
            .flex_shrink_0()
            .child(
                management_button(
                    "content-index-delete-selected",
                    tr(cx, "content-index.delete-selected"),
                )
                .outline()
                .disabled(blocked || self.selected.is_empty())
                .on_click(cx.listener(|panel, _, window, cx| panel.confirm_removal(window, cx))),
            )
            .child(
                management_button(
                    "content-index-upgrade-selected",
                    tr(cx, "content-index.upgrade-selected"),
                )
                .outline()
                .disabled(blocked || !self.has_upgrades(true))
                .on_click(
                    cx.listener(|panel, _, window, cx| panel.confirm_upgrade(true, window, cx)),
                ),
            )
            .child(
                management_button(
                    "content-index-upgrade-all",
                    tr(cx, "content-index.upgrade-all"),
                )
                .outline()
                .disabled(blocked || !self.has_upgrades(false))
                .on_click(
                    cx.listener(|panel, _, window, cx| panel.confirm_upgrade(false, window, cx)),
                ),
            )
            .child(
                management_button(
                    "content-index-reveal-selected",
                    tr(cx, "content-index.reveal"),
                )
                .ghost()
                .disabled(self.selected.is_empty())
                .on_click(cx.listener(|panel, _, window, cx| panel.reveal_selection(window, cx))),
            )
    }

    fn status(&self, cx: &App) -> Label {
        let (message, color) = if let Some(error) = &self.error {
            (tr(cx, error_message(error)).to_owned(), cx.theme().danger)
        } else {
            (self.status_text(cx), cx.theme().muted_foreground)
        };
        Label::new(message).text_sm().text_color(color)
    }

    fn status_text(&self, cx: &App) -> String {
        if self.working {
            return tr(cx, "content-index.working").into();
        }
        if self.files_busy {
            return tr(cx, "content-index.files-busy").into();
        }
        if let Some(progress) = self.progress {
            return interpolate(
                tr(cx, "content-index.progress"),
                &[
                    ("stage", tr(cx, stage(progress.stage))),
                    ("files", &progress.files.to_string()),
                    ("hashed", &progress.hashed.to_string()),
                    ("resolved", &progress.resolved.to_string()),
                ],
            );
        }
        if let Some(terminal) = self.terminal {
            return outcome(terminal.outcome, cx);
        }
        if self.active.is_some() {
            return tr(cx, "content-index.queued").into();
        }
        if self.instance.is_none() {
            return tr(cx, "content-index.no-instance").into();
        }
        if self.entries.is_empty() {
            return tr(cx, "content-index.empty").into();
        }
        interpolate(
            tr(cx, "content-index.count"),
            &[("files", &self.entries.len().to_string())],
        )
    }

    fn table(&self, cx: &mut Context<'_, Self>) -> Option<AnyElement> {
        if self.entries.is_empty() {
            return None;
        }
        let rows = self.rows(cx);
        let viewport = div()
            .relative()
            .flex_shrink_0()
            .child(rows)
            .child(ScrollableMask::new(Axis::Vertical, &self.table_scroll))
            .child(
                div()
                    .debug_selector(|| "content-index-scrollbar".into())
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(Scrollbar::width())
                    .child(
                        Scrollbar::vertical(&self.table_scroll)
                            .viewport_from_layout()
                            .mode(ScrollbarMode::Always),
                    ),
            );
        Some(
            v_flex()
                .id("content-index-table")
                .debug_selector(|| "content-index-table".into())
                .w_full()
                .flex_shrink_0()
                .border_1()
                .border_color(cx.theme().border)
                .rounded_md()
                .overflow_hidden()
                .child(self.table_header(cx))
                .child(viewport)
                .into_any_element(),
        )
    }

    fn rows(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let entries = Arc::clone(&self.entries);
        let selected = self.selected.clone();
        let panel = cx.weak_entity();
        let action: Rc<RowHandler> = Rc::new(move |action, window, cx| {
            let _ = panel.update(cx, |panel, cx| panel.row_action(action, window, cx));
        });
        let disabled = self.mutation_disabled();
        uniform_list("content-index-rows", entries.len(), move |range, _, cx| {
            entries[range]
                .iter()
                .map(|entry| row(entry, &selected, disabled, &action, cx))
                .collect()
        })
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .track_scroll(&self.table_scroll)
        .w_full()
        .flex_shrink_0()
        .h(rems((self.entries.len().min(8) as f32) * 2.0))
    }

    fn table_header(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let selectable = self.selectable_entries().count();
        let all = selectable > 0 && self.selected.len() == selectable;
        let checkbox = Checkbox::new("content-index-select-all")
            .small()
            .accessibility_label(tr(cx, "content-index.select-all"))
            .tooltip(tr(cx, "content-index.select-all"))
            .checked(all)
            .disabled(selectable == 0)
            .indeterminate(!all && !self.selected.is_empty())
            .on_click(cx.listener(|panel, checked, _, cx| panel.select_all(*checked, cx)));
        h_flex()
            .debug_selector(|| "content-index-header".into())
            .w_full()
            .h_7()
            .flex_shrink_0()
            .gap_2()
            .pl_2()
            .pr_4()
            .bg(cx.theme().muted)
            .child(checkbox_slot(Some(checkbox)))
            .children(
                COLUMNS
                    .iter()
                    .map(|(key, weight)| cell(tr(cx, key), *weight)),
            )
            .child(div().w_7().flex_shrink_0())
    }

    fn row_action(&mut self, action: RowAction, window: &mut Window, cx: &mut Context<'_, Self>) {
        match action {
            RowAction::Open(project) => cx.emit(OpenContentProject(project)),
            RowAction::Select(path, checked) => self.select_row(&path, checked, cx),
            RowAction::SetEnabled(path, enabled) => {
                self.set_entry_enabled(&path, enabled, window, cx)
            }
            RowAction::Reveal(path) => self.reveal(Some(path), window, cx),
            RowAction::Versions(path) => self.versions(&path, window, cx),
        }
    }
}

fn management_button(id: &'static str, label: &'static str) -> Button {
    Button::new(id)
        .debug_selector(|| id.into())
        .flex_shrink_1()
        .min_w_0()
        .small()
        .label(label)
        .tooltip(label)
}

fn error_message(error: &PanelError) -> &'static str {
    match error {
        PanelError::Admission(RefreshError::Busy) => "content-index.busy",
        PanelError::Admission(RefreshError::InstanceChanged) => "content-index.instance-changed",
        PanelError::Admission(RefreshError::Closed | RefreshError::Runtime) => {
            "content-index.failed"
        }
        PanelError::List => "content-index.list-failed",
    }
}

fn stage(stage: ContentStage) -> &'static str {
    match stage {
        ContentStage::Queued => "content-index.queued",
        ContentStage::Scanning => "content-index.scanning",
        ContentStage::Hashing => "content-index.hashing",
        ContentStage::Resolving => "content-index.resolving",
        ContentStage::Finishing => "content-index.finishing",
    }
}

fn outcome(outcome: RefreshOutcome, cx: &App) -> String {
    let key = match outcome {
        RefreshOutcome::Canceled => "content-index.canceled",
        RefreshOutcome::Failed(_) => "content-index.failed",
        RefreshOutcome::Completed(RemoteCoverage::Complete | RemoteCoverage::Modrinth) => {
            "content-index.complete"
        }
        RefreshOutcome::Completed(RemoteCoverage::Offline | RemoteCoverage::TimedOut) => {
            "content-index.offline"
        }
        RefreshOutcome::Completed(RemoteCoverage::IndexUnavailable) => {
            "content-index.index-unavailable"
        }
        RefreshOutcome::Completed(RemoteCoverage::CurseForgeSkipped) => {
            "content-index.curseforge-skipped"
        }
        RefreshOutcome::Completed(RemoteCoverage::RateLimited {
            retry_after_seconds,
        }) => {
            return interpolate(
                tr(cx, "content-index.rate-limited"),
                &[("seconds", &retry_after_seconds.to_string())],
            );
        }
    };
    tr(cx, key).into()
}
