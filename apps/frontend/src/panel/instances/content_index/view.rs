// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;
use std::{path::Path, rc::Rc};

use axlauncher_core::desktop::content::{
    ContentEntry, ContentStage, ContentState, Platform, ProjectRef, RefreshError, RefreshMode,
    RefreshOutcome, RemoteCoverage, UpdateState,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Axis, Button, ButtonVariants, Context, Disableable, ElementId,
    GroupBox, IntoElement, Label, ListSizingBehavior, ObjectFit, Render, ScrollableMask, Scrollbar,
    ScrollbarMode, Select, SharedString, Sizable, Window, div, h_flex, img, rems, uniform_list,
    v_flex,
};

use crate::i18n::{interpolate, tr};

use super::{ContentIndexDebug, OpenContentProject, PanelError};

const COLUMNS: [(&str, f32); 7] = [
    ("content-index.path", 2.0),
    ("content-index.state", 1.15),
    ("content-index.project", 1.4),
    ("content-index.authors", 1.2),
    ("content-index.installed", 0.95),
    ("content-index.latest", 0.95),
    ("content-index.update", 1.15),
];

impl Render for ContentIndexDebug {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        GroupBox::new()
            .id("content-index-debug")
            .title(
                Label::new(tr(cx, "content-index.title"))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                v_flex()
                    .gap_3()
                    .child(self.toolbar(cx))
                    .child(div().flex_shrink_0().child(self.status(cx)))
                    .children(self.table(cx)),
            )
    }
}

impl ContentIndexDebug {
    fn toolbar(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let label = tr(cx, "content-index.instance");
        h_flex()
            .debug_selector(|| "content-index-toolbar".into())
            .flex_shrink_0()
            .gap_2()
            .child(Label::new(label).text_sm())
            .child(
                Select::new(&self.picker)
                    .id("content-index-instance")
                    .accessibility_label(label)
                    .small()
                    .w_48()
                    .min_w_0(),
            )
            .child(
                Button::new("content-index-refresh")
                    .label(tr(cx, "content-index.refresh"))
                    .small()
                    .disabled(self.disabled() || self.active.is_some())
                    .on_click(
                        cx.listener(|panel, _, _, cx| panel.refresh(RefreshMode::Normal, cx)),
                    ),
            )
            .child(
                Button::new("content-index-revalidate")
                    .label(tr(cx, "content-index.revalidate"))
                    .outline()
                    .small()
                    .disabled(self.disabled() || self.active.is_some())
                    .on_click(
                        cx.listener(|panel, _, _, cx| panel.refresh(RefreshMode::Revalidate, cx)),
                    ),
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

    fn table(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        if self.entries.is_empty() {
            return None;
        }
        let entries = Arc::clone(&self.entries);
        let panel = cx.weak_entity();
        let open: Rc<OpenProject> = Rc::new(move |project, cx| {
            let _ = panel.update(cx, |_, cx| cx.emit(OpenContentProject(project)));
        });
        let rows = uniform_list("content-index-rows", entries.len(), move |range, _, cx| {
            entries[range]
                .iter()
                .map(|entry| row(entry, &open, cx))
                .collect()
        })
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .track_scroll(&self.table_scroll)
        .w_full()
        .flex_shrink_0()
        .h(rems((self.entries.len().min(8) as f32) * 2.0));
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
                .child(table_header(cx))
                .child(viewport)
                .into_any_element(),
        )
    }
}

fn table_header(cx: &App) -> impl IntoElement + use<> {
    h_flex()
        .debug_selector(|| "content-index-header".into())
        .w_full()
        .h_7()
        .flex_shrink_0()
        .gap_2()
        .pl_2()
        .pr_4()
        .bg(cx.theme().muted)
        .children(
            COLUMNS
                .iter()
                .map(|(key, weight)| cell(tr(cx, key), *weight)),
        )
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

fn cell(text: impl Into<SharedString>, weight: f32) -> impl IntoElement {
    let text = text.into();
    div()
        .debug_selector(|| format!("content-index-cell:{text}"))
        .flex_basis(rems(0.0))
        .flex_grow(weight)
        .min_w_0()
        .truncate()
        .text_xs()
        .child(text)
}

type OpenProject = dyn Fn(ProjectRef, &mut App);

fn row(entry: &ContentEntry, open: &Rc<OpenProject>, cx: &App) -> impl IntoElement + use<> {
    let details = entry.catalog_details();
    let columns = [
        entry.relative_path.clone(),
        entry_state(entry, cx),
        details.project_name.unwrap_or("—").to_owned(),
        authors(details.authors, cx),
        details.installed.unwrap_or("—").to_owned(),
        details.latest.unwrap_or("—").to_owned(),
        update(details.update, cx),
    ];
    h_flex()
        .debug_selector(|| format!("content-index-row:{}", entry.relative_path))
        .id(ElementId::Name(
            format!("content-index-row:{}", entry.relative_path).into(),
        ))
        .w_full()
        .h_8()
        .gap_2()
        .pl_2()
        .pr_4()
        .border_b_1()
        .border_color(cx.theme().border)
        .children(columns.into_iter().zip(COLUMNS).enumerate().map(
            |(index, (value, (_, width)))| {
                if index == 2 {
                    return project_cell(details.icon, details.project, value, width, open)
                        .into_any_element();
                }
                cell(value, width).into_any_element()
            },
        ))
}

fn authors(names: &[String], cx: &App) -> String {
    if names.is_empty() {
        return "—".into();
    }
    names.join(tr(cx, "discover.list-separator"))
}

fn project_cell(
    path: Option<&Path>,
    project: Option<&ProjectRef>,
    name: String,
    width: f32,
    open: &Rc<OpenProject>,
) -> impl IntoElement + use<> {
    let icon = div()
        .size_4()
        .flex_shrink_0()
        .rounded_sm()
        .overflow_hidden()
        .children(path.map(|path| {
            img(path.to_owned())
                .size_full()
                .object_fit(ObjectFit::Contain)
        }));
    let label = match project {
        Some(project) => {
            open_project_button(project.clone(), name, open.clone()).into_any_element()
        }
        None => cell(name, 1.0).into_any_element(),
    };
    h_flex()
        .gap_1()
        .flex_basis(rems(0.0))
        .flex_grow(width)
        .min_w_0()
        .child(icon)
        .child(label)
}

fn open_project_button(project: ProjectRef, name: String, open: Rc<OpenProject>) -> Button {
    Button::new(ElementId::Name(
        format!("content-index-project:{}", project.as_str()).into(),
    ))
    .ghost()
    .small()
    .min_w_0()
    .max_w_full()
    .overflow_hidden()
    .child(cell(name, 1.0))
    .on_click(move |_, _, cx| {
        open(project.clone(), cx);
    })
}

fn entry_state(entry: &ContentEntry, cx: &App) -> String {
    let state = match entry.state {
        ContentState::Unhashed => tr(cx, "content-index.unhashed"),
        ContentState::Unresolved => tr(cx, "content-index.unresolved"),
        ContentState::Unmatched => tr(cx, "content-index.unmatched"),
        ContentState::Identified(Platform::Modrinth) => "Modrinth",
        ContentState::Identified(Platform::CurseForge) => "CurseForge",
    };
    if entry.enabled {
        state.into()
    } else {
        interpolate(tr(cx, "content-index.disabled"), &[("state", state)])
    }
}

fn update(state: &UpdateState, cx: &App) -> String {
    match state {
        UpdateState::NotApplicable => "—".into(),
        UpdateState::Unchecked => tr(cx, "content-index.unchecked").into(),
        UpdateState::UpToDate { stale: false } => tr(cx, "content-index.up-to-date").into(),
        UpdateState::UpToDate { stale: true } => tr(cx, "content-index.stale").into(),
        UpdateState::Available {
            version,
            stale: true,
        } => interpolate(
            tr(cx, "content-index.stale-version"),
            &[("version", &version.label)],
        ),
        UpdateState::Available {
            version,
            stale: false,
        } => version.label.clone(),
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
        RefreshOutcome::Completed(RemoteCoverage::Offline) => "content-index.offline",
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
