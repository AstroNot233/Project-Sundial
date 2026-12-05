// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Controls for selecting and adding a local launcher account.

use axlauncher_core::desktop::accounts::{AccountSnapshot, LauncherId};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, Button, ButtonVariants, Context, Disableable, DropdownMenu, ElementId, IconName,
    Input, IntoElement, Label, PopupMenu, PopupMenuItem, WeakEntity, h_flex, v_flex,
};

use crate::i18n::{interpolate, tr};

use super::AccountsPanel;

impl AccountsPanel {
    pub(super) fn launcher_controls(
        &self,
        snapshot: &AccountSnapshot,
        disabled: bool,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        v_flex()
            .gap_2()
            .child(Label::new(tr(cx, "accounts.launcher.title")).text_sm())
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(Self::launcher_picker(snapshot, disabled, cx))
                    .child(
                        Input::new(&self.launcher_name)
                            .id("launcher-account-name")
                            .aria_label(tr(cx, "accounts.launcher.name"))
                            .w_48()
                            .disabled(disabled),
                    )
                    .child(
                        Button::new("add-launcher-account")
                            .label(tr(cx, "accounts.launcher.add"))
                            .ghost()
                            .disabled(disabled)
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.submit_launcher_form(window, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    fn launcher_picker(
        snapshot: &AccountSnapshot,
        disabled: bool,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let selected = snapshot.launcher();
        let anonymous = tr(cx, "accounts.launcher.anonymous");
        let options: Vec<_> = snapshot
            .launchers()
            .map(|launcher| {
                (
                    launcher.id(),
                    launcher.name().unwrap_or(anonymous).to_owned(),
                )
            })
            .collect();
        let label = options
            .iter()
            .find(|(id, _)| *id == selected)
            .map_or(tr(cx, "accounts.launcher.picker"), |(_, name)| name);
        let trigger = Button::new("launcher-account-picker")
            .label(label.to_owned())
            .accessibility_label(interpolate(
                tr(cx, "accounts.launcher.picker-name"),
                &[("name", label)],
            ))
            .outline()
            .icon(IconName::ChevronDown);
        if disabled {
            return trigger.disabled(true).into_any_element();
        }
        let view = cx.weak_entity();
        trigger
            .dropdown_menu(move |menu, _, _| Self::launcher_menu(menu, &options, selected, &view))
            .into_any_element()
    }

    fn launcher_menu(
        mut menu: PopupMenu,
        options: &[(LauncherId, String)],
        selected: LauncherId,
        view: &WeakEntity<Self>,
    ) -> PopupMenu {
        menu = menu.scrollable(true);
        for (id, name) in options {
            menu = menu.item(Self::launcher_menu_item(
                *id,
                name.clone(),
                *id == selected,
                view.clone(),
            ));
        }
        menu
    }

    fn launcher_menu_item(
        id: LauncherId,
        name: String,
        selected: bool,
        view: WeakEntity<Self>,
    ) -> PopupMenuItem {
        let item = PopupMenuItem::element(move |_, _| {
            Label::new(name.clone()).id(ElementId::Name(format!("launcher-option:{id}").into()))
        })
        .checked(selected);
        if selected {
            return item;
        }
        item.on_click(move |_, _, cx| {
            let _ = view.update(cx, |view, cx| view.select_launcher(id, cx));
        })
    }
}
