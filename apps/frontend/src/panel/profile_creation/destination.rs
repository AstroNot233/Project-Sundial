// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use crate::Loaded;
use crate::modpacks::{ImportEvent, ModpackImport};
use axlauncher_core::desktop::installation::{InstallRequest, InstallTarget};
use axlauncher_core::desktop::modpacks::DesktopModpacks;
use axlauncher_core::desktop::settings::{MinecraftRoot, SettingsSnapshot};
use axlauncher_core::install::prepare::Progress;
use axlauncher_core::state::profile::Game;
use axlauncher_ui::{AppContext, Context, Entity, Window};
use tokio::sync::watch;

use super::{super::RootView, ProfileCreation};
use crate::i18n::tr;

impl ProfileCreation {
    pub(in crate::panel) fn configure_roots(
        &mut self,
        settings: Option<&SettingsSnapshot>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.destination.configure(settings, window, cx);
        cx.notify();
    }

    fn set_progress(&mut self, progress: Option<Progress>, cx: &mut Context<'_, Self>) {
        self.install_progress = progress;
        cx.notify();
    }
}

impl RootView {
    pub(in crate::panel) fn new_modpack_import(
        loaded: &Loaded,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<ModpackImport> {
        let modpack = cx.new(|cx| ModpackImport::new(window, cx));
        modpack.update(cx, |view, cx| {
            view.set_enabled(loaded.paths.is_some(), cx);
            view.configure_roots(loaded.settings.as_ref(), window, cx);
        });
        cx.subscribe_in(&modpack, window, Self::modpack_event)
            .detach();
        modpack
    }

    pub(in crate::panel) fn modpack_event(
        &mut self,
        view: &Entity<ModpackImport>,
        event: &ImportEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let ImportEvent::InstallRequested = event;
        self.install_modpack(view, window, cx);
    }

    pub(in crate::panel) fn modpack_download_action(
        &mut self,
        _: &Entity<super::super::downloads::DownloadsPanel>,
        action: &super::super::downloads::ManualAction,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        use super::super::downloads::ManualAction;
        let options = SettingsSnapshot::download_options(self.settings.as_ref());
        match *action {
            ManualAction::Skip(id) => self.modpack.update(cx, |view, cx| {
                view.skip_manual_files(id, options, self.events.clone(), window, cx);
            }),
            ManualAction::Abandon(id) => self.modpack.update(cx, |view, cx| {
                view.abandon_download(id, window, cx);
            }),
        }
    }

    fn install_modpack(
        &mut self,
        view: &Entity<ModpackImport>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let options = SettingsSnapshot::download_options(self.settings.as_ref());
        let events = self.events.clone();
        let service = DesktopModpacks::new(paths, &events);
        view.update(cx, |view, cx| {
            view.install(service, options, events, window, cx)
        });
    }

    pub(in crate::panel) fn install_new_minecraft(
        &mut self,
        root: MinecraftRoot,
        name: String,
        game: &Game,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((data, target)) = self.paths.as_ref().zip(InstallTarget::for_game(game)) else {
            self.activity
                .error(tr(cx, "instances.create.loader.unsupported"));
            cx.notify();
            return;
        };
        let options = SettingsSnapshot::download_options(self.settings.as_ref());
        let request = match InstallRequest::new(data, target, options, &self.events) {
            Ok(request) => request,
            Err(error) => {
                self.activity.error(error.to_string());
                cx.notify();
                return;
            }
        };
        let input = name.clone();
        let (report, mut progress) = watch::channel(Progress::Version);
        self.profile_creation.update(cx, |form, cx| {
            form.set_progress(Some(Progress::Version), cx)
        });
        let mut task = cx.background_spawn(async move { install(request, &root, &input, report) });
        cx.spawn(async move |view, cx| loop {
            tokio::select! {
                result = &mut task => {
                    let _ = view.update(cx, |view, cx| {
                        view.profile_creation.update(cx, |form, cx| form.set_progress(None, cx));
                        view.show_creation(&name, result, cx);
                    });
                    return;
                }
                Ok(()) = progress.changed() => {
                    let value = *progress.borrow_and_update();
                    if view.update(cx, |view, cx| view.profile_creation.update(cx, |form, cx| form.set_progress(Some(value), cx))).is_err() {
                        return;
                    }
                }
            }
        }).detach();
    }
}

fn install(
    request: InstallRequest,
    root: &MinecraftRoot,
    name: &str,
    report: watch::Sender<Progress>,
) -> Result<std::path::PathBuf, String> {
    request.install_minecraft(root, name, |value| {
        if crate::installation_progress::should_report(value) {
            report.send_replace(value);
        }
    })
}
