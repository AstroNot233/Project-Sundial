// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    CheckboxState, Context, DesignIcon, IconName, IntoElement, TagKind, Window, cart_art,
    cart_caption, cart_header_action, cart_install_button, cart_instance_meta,
    cart_instance_selector, cart_list, cart_list_header, cart_list_title, cart_panel,
    cart_remove_button, cart_row, cart_row_name, cart_row_text, cart_section, filled_icon_button,
    h_flex, list_badge, quiet_row_checkbox, search_input, tag,
};

use super::super::{ComponentPreview, tr};

const ENTRIES: [(&str, &str, bool); 2] =
    [("Sodium", "0.6.13", false), ("Fabric API", "0.128.1", true)];

impl ComponentPreview {
    pub(in super::super) fn render_cart(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let top = cart_section()
            .child(cart_caption(tr(cx, "component-preview.install-to"), cx))
            .child(cart_instance_selector(
                "preview-cart-instance",
                DesignIcon::Box,
                tr(cx, "component-preview.instance-survival"),
                cart_instance_meta("fabric", "Fabric", "1.21.6", cx),
                cx,
            ))
            .child(search_input(&self.lists.cart_search, true, false, cx))
            .child(
                h_flex()
                    .gap_2()
                    .child(cart_install_button(
                        "preview-cart-install",
                        tr(cx, "component-preview.install"),
                        false,
                        cx,
                    ))
                    .child(filled_icon_button(
                        "preview-cart-delete",
                        IconName::Delete,
                        tr(cx, "component-preview.remove-selected"),
                        false,
                        cx,
                    )),
            );
        let header = cart_list_header()
            .child(
                h_flex()
                    .gap_2p5()
                    .child(quiet_row_checkbox(
                        "preview-cart-all",
                        tr(cx, "component-preview.select-all"),
                        CheckboxState::Indeterminate,
                        false,
                        window,
                        cx,
                    ))
                    .child(cart_list_title(tr(cx, "component-preview.mods"), cx))
                    .child(tag("preview-cart-count", TagKind::Count, "1/2", cx)),
            )
            .child(cart_header_action(
                "preview-cart-remove-selected",
                tr(cx, "component-preview.remove-selected"),
                false,
                cx,
            ));
        let mut rows = Vec::with_capacity(ENTRIES.len());
        for (index, (name, version, dependency)) in ENTRIES.iter().enumerate() {
            rows.push(cart_entry(index, name, version, *dependency, window, cx));
        }
        cart_panel(cx)
            .rounded_lg()
            .overflow_hidden()
            .child(top)
            .child(cart_list(cx).child(header).children(rows))
    }
}

fn cart_entry(
    index: usize,
    name: &'static str,
    version: &'static str,
    dependency: bool,
    window: &mut Window,
    cx: &mut Context<'_, ComponentPreview>,
) -> impl IntoElement + use<> {
    let state = if index == 0 {
        CheckboxState::Checked
    } else {
        CheckboxState::Unchecked
    };
    let name_line = cart_row_name(name, cx).when(dependency, |line| {
        line.child(list_badge(tr(cx, "component-preview.dependency"), cx))
    });
    let checkbox = quiet_row_checkbox(
        ("preview-cart-check", index),
        name,
        state,
        false,
        window,
        cx,
    );
    cart_row(("preview-cart-row", index), index, cx)
        .child(checkbox)
        .child(cart_art(cx).child(DesignIcon::Package))
        .child(cart_row_text(name_line, version, cx))
        .child(cart_remove_button(
            ("preview-cart-remove", index),
            tr(cx, "component-preview.remove-selected"),
            cx,
        ))
}
