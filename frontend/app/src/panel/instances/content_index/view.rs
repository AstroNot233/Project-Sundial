// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{rc::Rc, sync::Arc};

use axlauncher_core::desktop::content::{
    ContentStage, RefreshError, RefreshMode, RefreshOutcome, RemoteCoverage,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Axis, Button, CheckboxState, Context, Disableable, GroupBox,
    IntoElement, Label, ListColumn, ListRowKind, ListSizingBehavior, Render, ScrollableMask,
    Scrollbar, ScrollbarMode, Sizable, Window, compact_select, detail_toolbar_surface, div, h_flex,
    list_cell, list_header, list_header_cell, quiet_row_checkbox, secondary_button, uniform_list,
    v_flex,
};

use crate::i18n::{interpolate, tr};

use super::{ContentIndexDebug, OpenContentProject, PanelError};

mod page;
mod rows;
use rows::{RowAction, RowContext, RowHandler, rows};

/// Rows drawn before the table starts scrolling.
const VISIBLE_ROWS: usize = 8;

impl Render for ContentIndexDebug {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        if !self.debug_surface {
            return self.render_page(window, cx).into_any_element();
        }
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
                    .child(
                        detail_toolbar_surface(cx)
                            .rounded_lg()
                            .child(self.toolbar(cx))
                            .child(self.management_toolbar(cx)),
                    )
                    .child(
                        div()
                            .debug_selector(|| "content-index-status".into())
                            .flex_shrink_0()
                            .child(self.status(cx)),
                    )
                    .children(self.table(window, cx)),
            )
            .into_any_element()
    }
}

impl ContentIndexDebug {
    fn toolbar(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let label = tr(cx, "content-index.instance");
        let refresh_disabled = self.disabled() || self.active.is_some() || self.working;
        h_flex()
            .debug_selector(|| "content-index-toolbar".into())
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .gap_2()
            .when(self.debug_surface, |row| {
                row.child(Label::new(label).text_sm()).child(
                    compact_select(&self.picker, false, cx)
                        .id("content-index-instance")
                        .accessibility_label(label)
                        .w_48()
                        .min_w_0(),
                )
            })
            .children(self.browse_button(cx))
            .child(
                secondary_button("content-index-refresh", refresh_disabled, cx)
                    .debug_selector(|| "content-index-refresh-button".into())
                    .label(tr(cx, "content-index.refresh"))
                    .on_click(
                        cx.listener(|panel, _, _, cx| panel.refresh(RefreshMode::Normal, cx)),
                    ),
            )
            .child(
                Button::new("content-index-revalidate")
                    .debug_selector(|| "content-index-revalidate-button".into())
                    .label(tr(cx, "content-index.revalidate"))
                    .outline()
                    .disabled(refresh_disabled)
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

    fn table(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> Option<AnyElement> {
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
                .child(self.table_header(window, cx))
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
        let busy = self.mutation_disabled();
        let row_height = ListRowKind::Content.height().unwrap_or_default();
        uniform_list(
            "content-index-rows",
            entries.len(),
            move |range, window, cx| {
                let start = range.start;
                let context = RowContext {
                    index: start,
                    selected: &selected,
                    busy,
                    action: &action,
                };
                rows(&entries[range], context, window, cx)
            },
        )
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .track_scroll(&self.table_scroll)
        .w_full()
        .flex_shrink_0()
        .h(row_height * self.entries.len().min(VISIBLE_ROWS) as f32)
    }

    fn table_header(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let kind = ListRowKind::Content;
        let selectable = self.selectable_entries().count();
        let all = selectable > 0 && self.selected.len() == selectable;
        let state = if all {
            CheckboxState::Checked
        } else if self.selected.is_empty() {
            CheckboxState::Unchecked
        } else {
            CheckboxState::Indeterminate
        };
        let change = cx.listener(|panel, state: &CheckboxState, _, cx| {
            panel.select_all(*state == CheckboxState::Checked, cx)
        });
        let checkbox = quiet_row_checkbox(
            "content-index-select-all",
            tr(cx, "content-index.select-all"),
            state,
            selectable == 0,
            window,
            cx,
        )
        .on_change(move |next, _, window, cx| change(&next, window, cx));
        list_header(kind, cx)
            .debug_selector(|| "content-index-header".into())
            .child(list_cell(kind, ListColumn::Select).child(checkbox))
            .child(list_cell(kind, ListColumn::Art))
            .child(list_header_cell(
                kind,
                ListColumn::Primary,
                tr(cx, "content-index.project"),
                None,
                cx,
            ))
            .child(list_header_cell(
                kind,
                ListColumn::Version,
                tr(cx, "content-index.installed"),
                None,
                cx,
            ))
            .child(list_header_cell(
                kind,
                ListColumn::Actions,
                tr(cx, "content-index.actions"),
                None,
                cx,
            ))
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
