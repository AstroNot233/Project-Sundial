// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The inspector's action row: copy /tp, add a marker and mark the structure visited.

use super::{Action, Inspector, MarkerState};
use crate::i18n::tr;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, CheckboxState, Context, DesignIcon, Window, div, h_flex,
    primary_button, quiet_checkbox, rgb, secondary_button, text_input, v_flex,
};

impl Inspector {
    /// Copy /tp, add a marker with a name and color, and the visited checkbox.
    pub(super) fn actions(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> AnyElement {
        let MarkerState {
            done,
            drafting,
            color,
        } = (self.inputs.state)(cx);
        let state = if done {
            CheckboxState::Checked
        } else {
            CheckboxState::Unchecked
        };
        let toggle = cx.listener(|_, _: &(), _, cx| {
            cx.emit(Action::Visited);
            cx.notify();
        });
        let visited = quiet_checkbox(
            "structure-visited",
            tr(cx, "seed-map.visited"),
            state,
            false,
            window,
            cx,
        )
        .on_change(move |_, _, window, cx| toggle(&(), window, cx));
        let teleport = secondary_button("structure-teleport", false, cx)
            .icon(DesignIcon::ClipboardCopy)
            .label(tr(cx, "seed-map.copy-teleport"))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Action::Copy)));
        let add = if drafting {
            primary_button("structure-add-marker", false, cx)
        } else {
            secondary_button("structure-add-marker", false, cx)
        }
        .icon(DesignIcon::Pin)
        .label(tr(cx, "seed-map.add-marker"))
        .on_click(cx.listener(|_, _, _, cx| {
            cx.emit(Action::Marker);
            cx.notify();
        }));
        let draft = drafting.then(|| self.draft(color, cx));
        v_flex()
            .gap_2()
            .children(draft)
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .items_center()
                    .child(teleport)
                    .child(add)
                    .child(visited),
            )
            .into_any_element()
    }

    fn draft(&self, chosen: u32, cx: &Context<'_, Self>) -> AnyElement {
        let swatches = crate::panel::lab::journal::MARKER_COLORS
            .map(|color| self.swatch(color, chosen == color, cx));
        v_flex()
            .gap_2()
            .child(
                text_input(&self.inputs.name, false, cx)
                    .id("structure-marker-name")
                    .w_full(),
            )
            .child(h_flex().gap_1p5().children(swatches))
            .into_any_element()
    }

    fn swatch(&self, color: u32, chosen: bool, cx: &Context<'_, Self>) -> AnyElement {
        let ring = cx.theme().foreground;
        div()
            .id(("structure-marker-color", color as usize))
            .size_6()
            .rounded_full()
            .cursor_pointer()
            .bg(rgb(color))
            .when(chosen, |dot| dot.border_2().border_color(ring))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(Action::Color(color));
                cx.notify();
            }))
            .into_any_element()
    }
}
