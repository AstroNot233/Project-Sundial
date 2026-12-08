// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The panel as the instance content page draws it, and its route into Discover.

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    Context, DesignIcon, IntoElement, Window, detail_toolbar_surface, div, tonal_button, v_flex,
};

use crate::i18n::tr;

use super::super::{BrowseContent, ContentIndexDebug};

impl ContentIndexDebug {
    /// The instance page layout: the tools band edge to edge above the status and table.
    pub(super) fn render_page(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        v_flex()
            .id("content-index-debug")
            .w_full()
            .child(
                detail_toolbar_surface(cx)
                    .child(self.toolbar(cx))
                    .child(self.management_toolbar(cx)),
            )
            .child(
                v_flex()
                    .px_6()
                    .py_3()
                    .gap_3()
                    .child(
                        div()
                            .debug_selector(|| "content-index-status".into())
                            .flex_shrink_0()
                            .child(self.status(cx)),
                    )
                    .children(self.table(window, cx)),
            )
    }

    /// Opens Discover bound to this instance, from the instance page only.
    pub(super) fn browse_button(
        &self,
        cx: &mut Context<'_, Self>,
    ) -> Option<impl IntoElement + use<>> {
        if self.debug_surface {
            return None;
        }
        Some(
            tonal_button("content-index-browse", self.instance.is_none(), cx)
                .icon(DesignIcon::Compass)
                .label(tr(cx, "content-cart.browse"))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(BrowseContent))),
        )
    }
}
