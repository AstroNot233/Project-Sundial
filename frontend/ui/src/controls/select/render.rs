// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Trigger rendering for [`super::SelectState`].

use gpui_kit::{
    base::{
        Align, ElementExt as _, LogicalStyledExt as _, POPUP_PRIORITY, Placement, Positioner,
        TestSupportExt as _,
    },
    component::{
        ThemeStyled as _,
        select::{SelectDelegate, SelectItem},
    },
    prelude::FluentBuilder,
};

use super::SelectState;
use crate::{
    ActiveTheme, AnyElement, App, Context, Hsla, Icon, IconName, InteractiveElement, IntoElement,
    ParentElement, Render, ScrollStrategy, StatefulInteractiveElement, Styled, StyledExt as _,
    Window, deferred, div, h_flex, px, rgb, tokens,
};

impl<D> Render for SelectState<D>
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.scroll_to_selection(cx);
        let state = cx.entity();
        let allow_open = !(self.open || self.presentation.disabled);
        let focused =
            !self.presentation.disabled && (self.open || self.focus_handle.is_focused(window));

        div()
            .w_full()
            .relative()
            .on_prepaint(move |bounds, _, cx| {
                state.update(cx, |this, _| this.bounds = bounds);
            })
            .child(self.render_trigger(focused, allow_open, window, cx))
            .when(self.open, |root| {
                root.child(
                    deferred(
                        Positioner::side(self.bounds)
                            .placement(Placement::Bottom)
                            .align(Align::Start)
                            .offset(px(4.))
                            .margin(px(8.))
                            .child(self.render_popup(window, cx)),
                    )
                    .with_priority(POPUP_PRIORITY),
                )
            })
    }
}

impl<D> SelectState<D>
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    fn scroll_to_selection(&mut self, cx: &App) {
        if !self.open || self.scroll_to_checked_frames == 0 {
            return;
        }
        self.scroll_to_checked_frames = 0;
        if self.delegate.sections_count(cx) <= 1
            && let Some((ix, _)) = self.selection.as_ref()
        {
            self.list_scroll
                .scroll_to_item(ix.row, ScrollStrategy::Center);
        }
    }

    fn render_trigger(
        &self,
        focused: bool,
        allow_open: bool,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let colors = crate::Palette::current(cx).colors();
        let (bg, fg, elevation) = trigger_palette(
            self.presentation.disabled,
            self.presentation.active,
            colors,
            cx,
        );
        let trailing = self
            .presentation
            .icon
            .clone()
            .unwrap_or_else(|| Icon::new(IconName::ChevronDown))
            .size(tokens::SELECT_CHEVRON_SIZE)
            .text_color(if self.presentation.active && !self.presentation.disabled {
                fg
            } else {
                cx.theme().muted_foreground
            });

        h_flex()
            .id("select-trigger")
            .relative()
            .w_full()
            .h(tokens::SELECT_HEIGHT)
            .ps(tokens::SELECT_START, cx)
            .pe(tokens::SELECT_END, cx)
            .rounded(tokens::CONTROL_RADIUS)
            .items_center()
            .justify_between()
            .gap(tokens::SELECT_GAP)
            .text_size(tokens::SELECT_TEXT)
            .line_height(tokens::SELECT_LINE)
            .font_weight(tokens::SELECT_WEIGHT)
            .text_color(fg)
            .bg(bg)
            .when_some(elevation, |el, shadow| el.shadow(shadow))
            .refine_style(&self.presentation.style)
            .when(focused && !self.presentation.disabled, |el| {
                el.focus_ring_style(window, cx)
            })
            .when(self.presentation.disabled, |el| el.cursor_not_allowed())
            .when(!self.presentation.disabled, |el| el.cursor_pointer())
            .when(allow_open, |el| {
                el.on_click(cx.listener(|state, _, window, cx| state.open_from_trigger(window, cx)))
            })
            .test_support()
            .child(self.render_trigger_label(fg, cx))
            .child(trailing)
            .into_any_element()
    }

    fn render_trigger_label(&self, fg: Hsla, cx: &App) -> AnyElement {
        let mut is_placeholder = false;
        let text: AnyElement = match self.selection.as_ref() {
            Some((_, item)) => match item.display_title() {
                Some(el) => el,
                None => match self.presentation.title_prefix.as_ref() {
                    Some(prefix) => format!("{prefix}{}", item.title()).into_any_element(),
                    None => item.title().into_any_element(),
                },
            },
            None => {
                is_placeholder = true;
                self.presentation
                    .placeholder
                    .clone()
                    .unwrap_or_else(|| "Select".into())
                    .into_any_element()
            }
        };
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .when(is_placeholder, |el| {
                el.text_color(cx.theme().muted_foreground)
            })
            .when(!is_placeholder, |el| el.text_color(fg))
            .child(text)
            .into_any_element()
    }
}

fn trigger_palette(
    disabled: bool,
    active: bool,
    colors: &'static crate::palette_colors::Colors,
    cx: &App,
) -> (Hsla, Hsla, Option<Vec<crate::BoxShadow>>) {
    if disabled {
        return (
            cx.theme().tokens.secondary.opacity(0.5),
            cx.theme().muted_foreground.opacity(0.6),
            None,
        );
    }
    if active {
        return (
            rgb(colors.accent_soft).into(),
            rgb(colors.accent_text).into(),
            Some(colors.selected_chip_elevation()),
        );
    }
    (
        *cx.theme().tokens.secondary,
        cx.theme().foreground,
        Some(colors.secondary_elevation()),
    )
}
