// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Download debug wiring and activity projection for the root view.

use axlauncher_core::desktop::bootstrap::DataRoot;
use axlauncher_core::desktop::downloads::{DownloadCenter, debug_directory};
use axlauncher_core::desktop::settings::{DownloadOptions, SettingsSnapshot};
use axlauncher_ui::{AppContext, Context, Entity, Window};

use super::super::RootView;
use super::DownloadDebug;

impl RootView {
    pub(in crate::panel) fn new_download_debug(
        paths: Option<DataRoot>,
        settings: Option<&SettingsSnapshot>,
        center: DownloadCenter,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<DownloadDebug> {
        let options = SettingsSnapshot::download_options(settings);
        cx.new(|cx| {
            DownloadDebug::new(
                paths.as_ref().map(debug_directory),
                options,
                center,
                window,
                cx,
            )
        })
    }

    pub(in crate::panel) fn configure_download_debug(
        &self,
        options: DownloadOptions,
        cx: &mut Context<'_, Self>,
    ) {
        let data = self.paths.as_ref().map(debug_directory);
        self.download_debug
            .update(cx, |debug, cx| debug.configure(data, options, cx));
    }
}
