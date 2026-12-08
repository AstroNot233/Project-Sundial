// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeSet, rc::Rc};

use axlauncher_core::desktop::modpacks::ModpackOptionView;
use axlauncher_ui::ActiveTheme;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, App, CheckboxState, DesignIcon, Div, Icon, IntoElement, TagKind, Window, cart_art,
    cart_list_title, cart_row, cart_row_name, cart_row_text, div, h_flex, quiet_row_checkbox, rems,
    tag,
};

use crate::i18n::tr;

/// The width occupied by the cart's remove action on other rows.
const REMOVE_SLOT: axlauncher_ui::Rems = rems(1.5);

pub(crate) type ToggleOption = Rc<dyn Fn(&str, bool, &mut Window, &mut App)>;

pub(crate) fn option_rows(
    options: &[ModpackOptionView],
    selected: &BTreeSet<String>,
    disabled: bool,
    on_toggle: ToggleOption,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            let (label, detail) = option_text(option, cx);
            let option_id = option.id().to_owned();
            let checked = selected.contains(option.id());
            let toggle = on_toggle.clone();
            cart_row(("modpack-option", index), index, cx)
                .child(
                    quiet_row_checkbox(
                        ("modpack-option-check", index),
                        label.clone(),
                        check_state(checked),
                        disabled,
                        window,
                        cx,
                    )
                    .on_change(move |state, _, window, cx| {
                        toggle(&option_id, state == CheckboxState::Checked, window, cx)
                    }),
                )
                .child(
                    cart_art(cx).child(
                        Icon::new(DesignIcon::Package).text_color(cx.theme().muted_foreground),
                    ),
                )
                .child(cart_row_text(cart_row_name(label, cx), detail, cx))
                .child(div().size(REMOVE_SLOT))
                .into_any_element()
        })
        .collect()
}

pub(crate) fn options_header(
    selected: usize,
    total: usize,
    toggle_all: impl Fn(bool, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let state = match selected {
        0 => CheckboxState::Unchecked,
        count if count == total => CheckboxState::Checked,
        _ => CheckboxState::Indeterminate,
    };
    h_flex()
        .gap_2p5()
        .child(
            quiet_row_checkbox(
                "modpack-options-all",
                tr(cx, "modpack-options.select-all"),
                state,
                total == 0,
                window,
                cx,
            )
            .on_change(move |state, _, window, cx| {
                toggle_all(state == CheckboxState::Checked, window, cx)
            }),
        )
        .child(cart_list_title(tr(cx, "modpack-options.title"), cx))
        .child(tag(
            "modpack-options-count",
            TagKind::Count,
            format!("{selected}/{total}"),
            cx,
        ))
}

pub(crate) fn check_state(checked: bool) -> CheckboxState {
    if checked {
        CheckboxState::Checked
    } else {
        CheckboxState::Unchecked
    }
}

fn option_text(option: &ModpackOptionView, cx: &App) -> (String, String) {
    let label = option.label();
    if option.is_curseforge() {
        return (
            label.to_owned(),
            tr(cx, "modpack-options.curseforge-file").to_owned(),
        );
    }
    let file = label.rsplit('/').next().unwrap_or(label);
    (file.to_owned(), label.to_owned())
}
