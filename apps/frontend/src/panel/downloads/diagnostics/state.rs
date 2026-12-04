// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Download debug wiring and activity projection for the root view.

use axlauncher_core::desktop::settings::SettingsSnapshot;
use axlauncher_core::storage::DataDir;
use axlauncher_ui::{AppContext, Context, Entity, Window};

use super::super::RootView;
use super::DownloadDebug;

impl RootView {
    pub(in crate::panel) fn new_download_debug(
        paths: Option<DataDir>,
        settings: Option<&SettingsSnapshot>,
        center: axlauncher_core::desktop::downloads::DownloadCenter,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<DownloadDebug> {
        let options = SettingsSnapshot::download_options(settings);
        cx.new(|cx| DownloadDebug::new(paths, options, center, window, cx))
    }
}
