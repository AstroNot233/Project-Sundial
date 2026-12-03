// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Applying a settings snapshot to the panels that render it.

use axlauncher_core::storage::{DataDir, DataPath};
use axlauncher_ui::{AppContext, Context, Entity, InputState, Window};

use super::super::super::RootView;
use crate::i18n::tr;

impl RootView {
    pub(in crate::panel) fn new_root_input(
        paths: Option<&DataDir>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<InputState> {
        let root_text = Self::data_root_text(paths);
        cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr(cx, "settings.data-directory.label"))
                .default_value(root_text)
        })
    }

    pub(in crate::panel) fn data_root_text(paths: Option<&DataDir>) -> String {
        paths.map_or_else(String::new, |paths| {
            paths.path(DataPath::Root).display().to_string()
        })
    }
}
