// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Download debug wiring and activity projection for the root view.

use axlauncher_core::desktop::settings::{DownloadOptions, SettingsSnapshot};
use axlauncher_core::storage::DataDir;
use axlauncher_ui::{AppContext, Context, Entity, Window};

use crate::installations::Installation;
use crate::modpacks::ModpackImport;

use super::super::RootView;
use super::DownloadDebug;

impl RootView {
    pub(in crate::panel) fn new_download_debug(
        paths: Option<DataDir>,
        settings: Option<&SettingsSnapshot>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<DownloadDebug> {
        let options = DownloadOptions::from_snapshot(settings);
        cx.new(|cx| DownloadDebug::new(paths, options, window, cx))
    }

    pub(in crate::panel) fn modpack_download_changed(
        &mut self,
        _: Entity<ModpackImport>,
        cx: &mut Context<'_, Self>,
    ) {
        self.update_download_activity(cx);
        cx.notify();
    }

    pub(in crate::panel) fn update_download_activity(&self, cx: &mut Context<'_, Self>) {
        let active = self.modpack.read(cx).install_progress().is_some()
            || self
                .installations
                .values()
                .flat_map(|versions| versions.values())
                .any(|state| matches!(state, Installation::Running(_)));
        self.download_debug
            .update(cx, |debug, cx| debug.set_external_activity(active, cx));
    }
}
