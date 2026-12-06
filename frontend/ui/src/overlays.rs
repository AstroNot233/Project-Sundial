// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Quiet overlays use GPUI Kit's window-scoped dismissal and focus handling.

use gpui_kit::component::dialog::Dialog;
use gpui_kit::prelude::FluentBuilder;

use crate::{
    ActiveTheme, Anchor, AnyElement, AnyView, App, Button, ButtonVariants, DialogEntrance,
    DialogFooter, Disableable, ElementId, Hsla, Icon, IconName, IntoElement, Palette,
    ParentElement, SharedString, Styled, Tooltip, Window, WindowExt, div, primary_button, px, rgb,
    secondary_button, tokens,
};

/// Opens a centered dialog. Kit handles Escape, backdrop dismissal and focus restoration.
/// The builder can set a title, add form content and veto dismissal while saving.
pub fn open_quiet_dialog(
    window: &mut Window,
    cx: &mut App,
    build: impl Fn(Dialog, &mut Window, &mut App) -> Dialog + 'static,
) {
    window.open_dialog(cx, move |dialog, window, cx| {
        let dialog = dialog
            .centered()
            .width(tokens::DIALOG_WIDTH)
            .entrance(DialogEntrance::Fade)
            .p_5()
            .bg(surface(cx))
            .border_color(overlay_border(cx))
            .rounded(tokens::DIALOG_RADIUS);
        build(dialog, window, cx)
    });
}

/// Determines the emphasis and dismissal policy of a confirmation dialog.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfirmationKind {
    Standard,
    Destructive,
}

/// Opens an explicit confirmation. The action runs after closing the dialog.
/// Destructive confirmations close only through their buttons. Enter on the
/// surface itself never confirms either variant.
pub fn open_quiet_confirmation(
    window: &mut Window,
    cx: &mut App,
    kind: ConfirmationKind,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    actions: (impl Into<SharedString>, impl Into<SharedString>),
    action: impl Fn(&mut Window, &mut App) + 'static,
) {
    let (title, description, cancel, confirm) = (
        title.into(),
        description.into(),
        actions.0.into(),
        actions.1.into(),
    );
    let action = std::rc::Rc::new(action);
    let destructive = kind == ConfirmationKind::Destructive;
    window.open_alert_dialog(cx, move |dialog, _, cx| {
        let action = action.clone();
        let cancel = secondary_button("quiet-confirmation-cancel", false, cx)
            .label(cancel.clone())
            .on_click(|_, window, cx| window.close_dialog(cx));
        let confirm_button = if destructive {
            danger_button("quiet-confirmation-action", cx)
        } else {
            primary_button("quiet-confirmation-action", false, cx)
        };
        let confirm = confirm_button
            .label(confirm.clone())
            .on_click(move |_, window, cx| {
                window.close_dialog(cx);
                action(window, cx);
            });
        dialog
            .centered()
            .width(tokens::DIALOG_WIDTH)
            .entrance(DialogEntrance::Fade)
            .keyboard(!destructive)
            .on_ok(|_, _, _| false)
            .p_5()
            .bg(surface(cx))
            .border_color(overlay_border(cx))
            .rounded(tokens::DIALOG_RADIUS)
            .when(destructive, |dialog| dialog.icon(danger_icon()))
            .title(title.clone())
            .description(description.clone())
            .footer(DialogFooter::new().child(cancel).child(confirm))
    });
}

fn danger_button(id: &'static str, cx: &App) -> Button {
    let red = rgb(tokens::PROGRESS_ERROR);
    primary_button(id, false, cx)
        .danger()
        .bg(red)
        .text_color(rgb(0x1E1418))
}

fn danger_icon() -> impl IntoElement {
    let red: Hsla = rgb(tokens::PROGRESS_ERROR).into();
    div()
        .flex()
        .items_center()
        .justify_center()
        .size(tokens::CONTROL_HEIGHT)
        .rounded_full()
        .bg(red.opacity(0.16))
        .child(Icon::new(IconName::TriangleAlert).text_color(red))
}

pub(super) fn surface(cx: &App) -> Hsla {
    rgb(Palette::current(cx).colors().surface).into()
}

pub(super) fn overlay_border(cx: &App) -> Hsla {
    let ink = if cx.theme().is_dark() {
        0xFFFFFF
    } else {
        0x000000
    };
    Hsla::from(rgb(ink)).opacity(0.12)
}

/// Builds an anchored surface for controls that operate directly in the popup.
/// Pass a stable ID and a button without an independent click handler.
pub fn quiet_popover(
    id: impl Into<ElementId>,
    trigger: Button,
    disabled: bool,
    cx: &App,
    content: impl IntoElement,
) -> AnyElement {
    if disabled {
        return trigger.disabled(true).into_any_element();
    }
    let colors = Palette::current(cx).colors();
    let surface = div()
        .rounded(tokens::POPUP_RADIUS)
        .p(tokens::MENU_PADDING)
        .bg(rgb(colors.menu_bg))
        .shadow(colors.menu_elevation())
        .text_color(cx.theme().popover_foreground)
        .child(content)
        .into_any_element();
    crate::menu::anchored_element_popup(id.into(), trigger, Anchor::TopLeft, true, surface)
}

/// Builds a tooltip for text truncation or other non-button triggers.
/// Icon buttons can use Kit's managed `tooltip` and `tooltip_placement` builders.
pub fn quiet_tooltip(label: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> AnyView {
    Tooltip::new(label.into())
        .m_0()
        .justify_center()
        .bg(surface(cx))
        .border_color(overlay_border(cx))
        .px(px(10.))
        .py(px(6.))
        .max_w(px(280.))
        .rounded(px(6.))
        .text_xs()
        .text_center()
        .build(window, cx)
}
