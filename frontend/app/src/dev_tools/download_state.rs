// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Download debug wiring and activity projection for the root view.

use axlauncher_core::desktop::events::DesktopEvents;
use axlauncher_core::desktop::settings::{DownloadOptions, SettingsSnapshot};
use axlauncher_ui::{AppContext, Context, Entity, Window};

use super::super::RootView;
use super::DownloadDebug;

impl RootView {
    pub(in crate::panel) fn new_download_debug(
        loaded: &crate::Loaded,
        events: &DesktopEvents,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<DownloadDebug> {
        let options = SettingsSnapshot::download_options(loaded.settings.as_ref());
        cx.new(|cx| {
            DownloadDebug::new(
                loaded.paths.clone(),
                options,
                events.download_center(),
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
        self.download_debug.update(cx, |debug, cx| {
            debug.configure(self.paths.clone(), options, cx)
        });
    }
}
