// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Instance rows and their launch actions.

use std::path::Path;

use axlauncher_core::desktop::instance_model::Instance;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    App, Button, DesignIcon, Div, ElementId, IconName, InteractiveElement, ListRowKind, Stateful,
    Window, compact_secondary_button, h_flex, list_actions, list_art, list_game_version,
    list_icon_button, list_loader, list_meta, list_meta_line, list_primary, list_row, list_title,
};

use crate::i18n::{language, tr};
use crate::launches::Launch;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::panel) enum RowAction {
    Select,
    Launch,
    Stop,
    Details,
}

#[derive(Clone, Copy)]
pub(super) struct Availability {
    pub(super) changing_folder: bool,
    pub(super) launch_pending: bool,
}

/// What one row's buttons need to know about its profile.
struct ActionState<'a> {
    directory: &'a Path,
    launch: Option<&'a Launch>,
    launchable: bool,
    has_report: bool,
    availability: Availability,
}

/// One instance row; clicking it or its select action inspects the instance.
pub(super) struct RowState<'a> {
    pub(super) index: usize,
    pub(super) selected: bool,
    pub(super) launch: Option<&'a (String, Launch)>,
    pub(super) has_report: bool,
    pub(super) availability: Availability,
}

pub(super) fn row(
    instance: &Instance,
    state: RowState<'_>,
    cx: &App,
    on_action: impl Fn(RowAction, &mut Window, &mut App) + Clone + 'static,
) -> Stateful<Div> {
    let kind = ListRowKind::Instance;
    let action = row_actions(instance, &state, cx, on_action.clone());
    let path = instance.location().directory();
    let select = on_action.clone();
    list_row(
        ElementId::Name(format!("instance-row:{}", path.display()).into()),
        kind,
        state.index,
        state.selected,
        cx,
    )
    .on_click(move |_, window, cx| select(RowAction::Select, window, cx))
    .child(list_art(kind, cx).child(DesignIcon::Box))
    .child(description(instance, action.message, cx))
    .child({
        let kind = loader_kind(instance);
        list_loader(kind, loader_label(kind), cx)
    })
    .child(list_game_version(base_version(instance, cx), cx))
    .child(
        list_actions(kind)
            .child(select_button(instance, state.selected, cx, on_action))
            .children(action.buttons),
    )
}

/// The stored loader kind, or `vanilla` for a game without one.
pub(in crate::panel) fn loader_kind(instance: &Instance) -> &str {
    instance
        .game()
        .and_then(|game| game.loader().map(|loader| loader.kind()))
        .unwrap_or(VANILLA)
}

const VANILLA: &str = "vanilla";

/// The product name a loader kind is spelled with in the user interface.
pub(in crate::panel) fn loader_label(kind: &str) -> String {
    match kind {
        VANILLA => "Vanilla",
        "fabric" => "Fabric",
        "legacy-fabric" => "Legacy Fabric",
        "quilt" => "Quilt",
        "forge" => "Forge",
        "neoforge" => "NeoForge",
        "optifine" => "OptiFine",
        other => other,
    }
    .to_owned()
}

fn base_version(instance: &Instance, cx: &App) -> String {
    let Some(game) = instance.game() else {
        return tr(cx, "instances.no-version").to_owned();
    };
    game.base()
        .unwrap_or_else(|| tr(cx, "instances.no-version"))
        .to_owned()
}

/// The row's launch controls and status line.
struct RowActions {
    buttons: Option<Div>,
    message: Option<String>,
}

fn row_actions(
    instance: &Instance,
    state: &RowState<'_>,
    cx: &App,
    on_action: impl Fn(RowAction, &mut Window, &mut App) + Clone + 'static,
) -> RowActions {
    let Some(game) = instance.game() else {
        return RowActions {
            buttons: None,
            message: None,
        };
    };
    let version = game.version().or_else(|| game.base());
    let launch = state.launch.and_then(|(started_version, launch)| {
        (launch.is_active() || version == Some(started_version.as_str())).then_some(launch)
    });
    instance_actions(
        ActionState {
            directory: instance.location().directory(),
            launch,
            launchable: version.is_some(),
            has_report: state.has_report,
            availability: state.availability,
        },
        cx,
        on_action,
    )
}

fn select_button(
    instance: &Instance,
    selected: bool,
    cx: &App,
    on_action: impl Fn(RowAction, &mut Window, &mut App) + 'static,
) -> Button {
    let path = instance.location().directory();
    list_icon_button(
        ElementId::Name(format!("inspect:{}", path.display()).into()),
        ListRowKind::Instance,
        IconName::Check,
        crate::i18n::interpolate(
            tr(cx, "instances.select-name"),
            &[("name", instance.name())],
        ),
        cx,
    )
    .toggled(selected)
    .on_click(move |_, window, cx| on_action(RowAction::Select, window, cx))
}

fn description(instance: &Instance, message: Option<String>, cx: &App) -> Div {
    let kind = ListRowKind::Instance;
    let directory = instance.location().directory().display();
    let root = instance
        .location()
        .label(tr(cx, "settings.workspace.label"));
    list_primary(
        kind,
        list_title(kind, instance.name().to_owned(), false, cx),
    )
    .child(
        list_meta_line()
            .child(list_meta(Some(IconName::Folder.into()), root, cx))
            .children(message.map(|message| {
                h_flex()
                    .id(ElementId::Name(
                        format!("install-status:{directory}").into(),
                    ))
                    .min_w_0()
                    .child(list_meta(None, message, cx))
            })),
    )
}

fn instance_actions(
    state: ActionState<'_>,
    cx: &App,
    on_action: impl Fn(RowAction, &mut Window, &mut App) + Clone + 'static,
) -> RowActions {
    let ActionState {
        directory,
        launch,
        launchable,
        has_report,
        availability,
    } = state;
    let message = launch.map(|status| status.message(language(cx)).into_owned());
    let buttons = h_flex()
        .gap_1()
        .children(has_report.then(|| {
            let action = on_action.clone();
            super::crash_dialog::details_button(
                directory,
                move |window, cx| action(RowAction::Details, window, cx),
                cx,
            )
        }))
        .children(launchable.then(|| {
            launch_button(
                directory,
                launch,
                availability.changing_folder || availability.launch_pending,
                on_action,
                cx,
            )
        }));
    RowActions {
        buttons: Some(buttons),
        message,
    }
}

fn launch_button(
    directory: &Path,
    launch: Option<&Launch>,
    busy: bool,
    on_action: impl Fn(RowAction, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Button {
    let action = launch_action(launch);
    let disabled = match action {
        RowAction::Stop => matches!(launch, Some(Launch::Stopping)),
        _ => busy,
    };
    let key = match action {
        RowAction::Stop => "launch.stop",
        _ => "instances.launch",
    };
    compact_secondary_button(
        ElementId::Name(format!("launch:{}", directory.display()).into()),
        disabled,
        cx,
    )
    .label(tr(cx, key))
    .on_click(move |_, window, cx| on_action(action, window, cx))
}

pub(super) fn launch_action(launch: Option<&Launch>) -> RowAction {
    match launch {
        Some(status) if status.is_active() => RowAction::Stop,
        _ => RowAction::Launch,
    }
}

#[cfg(test)]
#[path = "../../../../../tests/frontend/app/src/panel/instances/instance_row.rs"]
mod tests;
