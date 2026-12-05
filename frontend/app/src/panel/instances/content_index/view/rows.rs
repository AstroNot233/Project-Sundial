// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{path::Path, rc::Rc};

use axlauncher_core::desktop::content::{
    ContentEntry, ContentState, Platform, ProjectRef, ResourceKind, UpdateState,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, Anchor, App, Button, ButtonVariants, Checkbox, Div, ElementId, IconName,
    IntoElement, ObjectFit, PopupMenuItem, SharedString, Sizable, Window, div, h_flex, img,
    quiet_dropdown, quiet_tooltip, rems,
};

use super::super::selection::Selection;
use crate::i18n::{interpolate, tr};

const PROJECT_COLUMN: usize = 3;
const PATH_WIDTH: f32 = 2.0;

pub(super) const COLUMNS: [(&str, f32); 8] = [
    ("content-index.path", PATH_WIDTH),
    ("content-index.kind", 1.0),
    ("content-index.state", 1.15),
    ("content-index.project", 1.4),
    ("content-index.authors", 1.2),
    ("content-index.installed", 0.95),
    ("content-index.latest", 0.95),
    ("content-index.update", 1.15),
];

pub(super) fn cell(text: impl Into<SharedString>, weight: f32) -> Div {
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

pub(super) enum RowAction {
    Open(ProjectRef),
    Select(String, bool),
    SetEnabled(String, bool),
    Reveal(String),
    Versions(String),
}

pub(super) type RowHandler = dyn Fn(RowAction, &mut Window, &mut App);

pub(super) fn row(
    entry: &ContentEntry,
    selected: &Selection,
    busy: bool,
    action: &Rc<RowHandler>,
    cx: &App,
) -> impl IntoElement + use<> {
    let details = entry.catalog_details();
    let path = &entry.relative_path;
    let full_path: SharedString = path.clone().into();
    let columns = [
        kind_label(entry.kind(), cx).to_owned(),
        entry_state(entry, cx),
        details.project_name.unwrap_or("—").to_owned(),
        authors(details.authors, cx),
        details.installed.unwrap_or("—").to_owned(),
        details.latest.unwrap_or("—").to_owned(),
        update(details.update, cx),
    ];
    h_flex()
        .debug_selector(|| format!("content-index-row:{path}"))
        .id(ElementId::Name(format!("content-index-row:{path}").into()))
        .w_full()
        .h_8()
        .gap_2()
        .pl_2()
        .pr_4()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(checkbox_slot((entry.kind() == ResourceKind::Mod).then(
            || row_checkbox(path, selected.contains(path), action.clone()),
        )))
        .child(
            cell(full_path.clone(), PATH_WIDTH)
                .id("path")
                .tooltip(move |window, cx| quiet_tooltip(full_path.clone(), window, cx)),
        )
        .children(COLUMNS.into_iter().enumerate().skip(1).zip(columns).map(
            |((index, (_, width)), value)| {
                if index == PROJECT_COLUMN {
                    return project_cell(details.icon, details.project, path, value, width, action)
                        .into_any_element();
                }
                cell(value, width).into_any_element()
            },
        ))
        .child(row_menu(entry, busy, action.clone(), cx))
}

pub(super) fn checkbox_slot(checkbox: Option<Checkbox>) -> impl IntoElement {
    h_flex()
        .justify_center()
        .w_6()
        .flex_shrink_0()
        .children(checkbox)
}

fn row_checkbox(path: &str, checked: bool, action: Rc<RowHandler>) -> Checkbox {
    let path = path.to_owned();
    Checkbox::new(ElementId::Name(format!("select:{path}").into()))
        .small()
        .accessibility_label(path.clone())
        .checked(checked)
        .on_click(move |checked, window, cx| {
            action(RowAction::Select(path.clone(), *checked), window, cx)
        })
}

fn row_menu(
    entry: &ContentEntry,
    busy: bool,
    action: Rc<RowHandler>,
    cx: &App,
) -> impl IntoElement + use<> {
    let path = entry.relative_path.clone();
    let is_mod = entry.kind() == ResourceKind::Mod;
    let enabled = !entry.enabled;
    let versions = entry.catalog_details().project.is_some() && !busy;
    let label = tr(cx, "content-index.row-actions");
    let trigger = Button::new(ElementId::Name(format!("content-actions:{path}").into()))
        .debug_selector(|| format!("content-index-row-menu:{path}"))
        .small()
        .ghost()
        .icon(IconName::Ellipsis)
        .accessibility_label(label)
        .tooltip(label);
    h_flex()
        .w_7()
        .flex_shrink_0()
        .justify_end()
        .child(quiet_dropdown(
            trigger,
            Anchor::TopRight,
            false,
            move |menu, _, cx| {
                let reveal = row_menu_item(
                    &path,
                    &action,
                    RowAction::Reveal,
                    tr(cx, "content-index.reveal"),
                );
                if !is_mod {
                    return menu.item(reveal);
                }
                menu.item(toggle_item(&path, &action, enabled, cx).disabled(busy))
                    .item(reveal)
                    .item(
                        row_menu_item(
                            &path,
                            &action,
                            RowAction::Versions,
                            tr(cx, "content-index.versions"),
                        )
                        .disabled(!versions),
                    )
            },
        ))
}

fn kind_label(kind: ResourceKind, cx: &App) -> &'static str {
    match kind {
        ResourceKind::Mod => tr(cx, "discover.kind.mod"),
        ResourceKind::ResourcePack => tr(cx, "discover.kind.resource-pack"),
        ResourceKind::ShaderPack => tr(cx, "discover.kind.shader"),
        ResourceKind::DataPack => tr(cx, "discover.kind.data-pack"),
        ResourceKind::Schematic | ResourceKind::World | ResourceKind::Screenshot => "—",
    }
}

fn toggle_item(path: &str, action: &Rc<RowHandler>, enabled: bool, cx: &App) -> PopupMenuItem {
    let (path, action) = (path.to_owned(), action.clone());
    let key = if enabled {
        "content-index.enable"
    } else {
        "content-index.disable"
    };
    PopupMenuItem::new(tr(cx, key)).on_click(move |_, window, cx| {
        action(RowAction::SetEnabled(path.clone(), enabled), window, cx);
    })
}

fn row_menu_item(
    path: &str,
    action: &Rc<RowHandler>,
    request: fn(String) -> RowAction,
    label: &str,
) -> PopupMenuItem {
    let (path, action) = (path.to_owned(), action.clone());
    PopupMenuItem::new(label.to_owned())
        .on_click(move |_, window, cx| action(request(path.clone()), window, cx))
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
    row_path: &str,
    name: String,
    width: f32,
    action: &Rc<RowHandler>,
) -> impl IntoElement + use<> {
    let icon = div()
        .size_4()
        .flex_shrink_0()
        .rounded_sm()
        .overflow_hidden()
        .children(path.map(|path| {
            img(path.to_owned())
                .debug_selector(|| format!("content-index-project-icon:{row_path}"))
                .size_full()
                .object_fit(ObjectFit::Contain)
        }));
    let label = match project {
        Some(project) => {
            open_project_button(project.clone(), row_path, name, action.clone()).into_any_element()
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

fn open_project_button(
    project: ProjectRef,
    path: &str,
    name: String,
    action: Rc<RowHandler>,
) -> Button {
    Button::new(ElementId::Name(
        format!("content-index-project:{path}").into(),
    ))
    .ghost()
    .small()
    .flex_shrink_1()
    .min_w_0()
    .max_w_full()
    .tooltip(name.clone())
    .label(name)
    .debug_selector(|| format!("content-index-project-name:{path}"))
    .on_click(move |_, window, cx| action(RowAction::Open(project.clone()), window, cx))
}

#[cfg(test)]
#[path = "../../../../../../../tests/frontend/app/src/panel/instances/content_index/view/rows.rs"]
mod tests;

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
