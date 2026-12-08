// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::bootstrap::DataRoot;
use axlauncher_ui::{AppContext, Context, Entity, Window};

use crate::panel::RootView;

use super::{Choice, ContentIndexDebug};

impl RootView {
    pub(in crate::panel) fn defer_content_index(&self, cx: &mut Context<'_, Self>) {
        if !self.content_surface_is_open() {
            return;
        }
        let window = self.content_index.read(cx).window;
        let panel = self.content_index.clone();
        let (data, choices, debug) = self.content_surface();
        if let Err(error) = cx.update_window(window, |_, window, cx| {
            update_inventory(&panel, data, choices, debug, false, window, cx);
        }) {
            tracing::debug!(%error, "Could not refresh the content inventory window");
        }
    }

    pub(in crate::panel) fn sync_content_index(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.show_content_index(false, window, cx);
    }

    pub(in crate::panel) fn open_content_index(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.show_content_index(true, window, cx);
    }

    pub(in crate::panel) fn close_content_index(&self, cx: &mut Context<'_, Self>) {
        self.content_index.update(cx, |panel, _| panel.close());
    }

    fn show_content_index(&self, opening: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        let (data, choices, debug) = self.content_surface();
        update_inventory(
            &self.content_index,
            data,
            choices,
            debug,
            opening,
            window,
            cx,
        );
    }

    pub(in crate::panel) fn content_surface_is_open(&self) -> bool {
        self.content_debug_surface() || self.content_instance().is_some()
    }

    fn content_debug_surface(&self) -> bool {
        #[cfg(feature = "dev-tools")]
        return self.debug_page_is_open();
        #[cfg(not(feature = "dev-tools"))]
        false
    }

    fn content_surface(&self) -> (Option<DataRoot>, Vec<Choice>, bool) {
        let debug = self.content_debug_surface();
        (self.paths.clone(), self.content_index_choices(debug), debug)
    }

    fn content_index_choices(&self, debug: bool) -> Vec<Choice> {
        self.instances
            .entries()
            .filter(|entry| debug || self.content_instance() == Some(entry.id()))
            .filter_map(|entry| {
                Choice::from_entry(
                    entry,
                    self.instance_files_busy(entry.location().directory()),
                )
            })
            .collect()
    }

    pub(in crate::panel) fn sync_content_busy(&self, cx: &mut Context<'_, Self>) {
        let (_, choices, _) = self.content_surface();
        self.content_index
            .update(cx, |panel, cx| panel.update_busy(choices, cx));
    }
}

fn update_inventory(
    panel: &Entity<ContentIndexDebug>,
    data: Option<DataRoot>,
    choices: Vec<Choice>,
    debug: bool,
    opening: bool,
    window: &mut Window,
    cx: &mut axlauncher_ui::App,
) {
    panel.update(cx, |panel, cx| {
        panel.set_surface(data, choices, debug, opening, window, cx)
    });
}
