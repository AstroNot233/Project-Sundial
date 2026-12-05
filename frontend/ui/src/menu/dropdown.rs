// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Popover host wiring [`QuietMenu`] to a Quiet button trigger.

use std::rc::Rc;

use gpui_kit::component::popover::{Popover, PopoverState};

use crate::{
    Anchor, AnyElement, App, AppContext, Button, Context, Disableable, DismissEvent, ElementId,
    Entity, Focusable, InteractiveElement, IntoElement, Pixels, RenderOnce, WeakEntity, Window, px,
};

use super::QuietMenu;

const POPUP_OFFSET: Pixels = px(4.);

#[derive(Default)]
struct DropdownState {
    menu: Option<Entity<QuietMenu>>,
}

type MenuBuilder = Rc<dyn Fn(QuietMenu, &mut Window, &mut Context<'_, QuietMenu>) -> QuietMenu>;

#[derive(gpui_kit::IntoElement)]
struct QuietDropdown {
    id: ElementId,
    trigger: Button,
    anchor: Anchor,
    build: MenuBuilder,
}

impl RenderOnce for QuietDropdown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state_id = ElementId::Name(format!("quiet-dropdown-state:{:?}", self.id).into());
        let popover_id = ElementId::Name(format!("quiet-dropdown-popover:{:?}", self.id).into());
        let menu_state = window.use_keyed_state(state_id, cx, |_, _| DropdownState::default());
        let on_close_state = menu_state.downgrade();
        let build = self.build;

        Popover::new(popover_id)
            .appearance(false)
            .overlay_closable(false)
            .offset(POPUP_OFFSET)
            .anchor(self.anchor)
            .trigger(self.trigger)
            .on_open_change(move |open, _, cx| clear_closed_menu(*open, &on_close_state, cx))
            .content(move |_, window, cx| open_or_reuse_menu(&menu_state, &build, window, cx))
    }
}

fn clear_closed_menu(open: bool, state: &WeakEntity<DropdownState>, cx: &mut App) {
    if !open {
        _ = state.update(cx, |state, _| state.menu = None);
    }
}

fn open_or_reuse_menu(
    menu_state: &Entity<DropdownState>,
    build: &MenuBuilder,
    window: &mut Window,
    cx: &mut Context<'_, PopoverState>,
) -> Entity<QuietMenu> {
    if let Some(menu) = menu_state.read(cx).menu.clone() {
        return menu;
    }
    let menu = cx.new(|cx| build(QuietMenu::new(cx), window, cx));
    menu_state.update(cx, |state, _| state.menu = Some(menu.clone()));
    menu.focus_handle(cx).focus(window, cx);
    subscribe_dismiss(&menu, menu_state, window, cx);
    menu
}

fn subscribe_dismiss(
    menu: &Entity<QuietMenu>,
    menu_state: &Entity<DropdownState>,
    window: &mut Window,
    cx: &mut Context<'_, PopoverState>,
) {
    let popover = cx.entity().downgrade();
    let weak_state = menu_state.downgrade();
    window
        .subscribe(menu, cx, move |_, _: &DismissEvent, window, cx| {
            dismiss_popover(&popover, &weak_state, window, cx);
        })
        .detach();
}

fn dismiss_popover(
    popover: &WeakEntity<PopoverState>,
    weak_state: &WeakEntity<DropdownState>,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(popover) = popover.upgrade() {
        popover.update(cx, |popover, cx| popover.dismiss(window, cx));
    }
    _ = weak_state.update(cx, |state, _| state.menu = None);
}

/// Attaches a Quiet dropdown menu to a button trigger.
pub fn quiet_dropdown(
    mut trigger: Button,
    anchor: Anchor,
    disabled: bool,
    build: impl Fn(QuietMenu, &mut Window, &mut Context<'_, QuietMenu>) -> QuietMenu + 'static,
) -> AnyElement {
    if disabled {
        return trigger.disabled(true).into_any_element();
    }
    let id = trigger
        .interactivity()
        .element_id
        .clone()
        .unwrap_or_else(|| ElementId::Name("quiet-dropdown".into()));
    QuietDropdown {
        id,
        trigger,
        anchor,
        build: Rc::new(build),
    }
    .into_any_element()
}
