// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Launch button state shared by the desktop's instance views.

use std::path::Path;

use axlauncher_core::desktop::instance_model::Instance;
use axlauncher_ui::{App, Context};

use crate::i18n::tr;
use crate::launches::Launch;

use super::RootView;

impl RootView {
    pub(in crate::panel) fn launch_button_label(
        &self,
        directory: &Path,
        idle: &'static str,
        cx: &App,
    ) -> &'static str {
        let label = match self.launches.get(directory).map(|(_, status)| status) {
            Some(Launch::Installing) => "launch.installing",
            Some(Launch::Starting) => "launch.starting",
            _ => idle,
        };
        tr(cx, label)
    }

    pub(in crate::panel) fn launch_button_disabled(
        &self,
        entry: &Instance,
        cx: &Context<'_, Self>,
    ) -> bool {
        self.instance_files_busy(entry.location().directory())
            || self.account_selection_pending(cx)
            || self.java_write_pending(entry, cx)
            || !entry
                .game()
                .is_some_and(|game| game.version().or_else(|| game.base()).is_some())
    }
}
