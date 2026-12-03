// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::path::PathBuf;

use axlauncher_core::desktop::{
    events::DesktopEvents,
    modpacks::{
        DesktopModpacks, ModpackInstallError, ModpackInstallHandle, ModpackInstallTerminal,
        ModpackProgressEvent, ModpackTerminalOutcome,
    },
    sources::DownloadOptions,
};
use axlauncher_ui::{AppContext, AsyncWindowContext, Context, WeakEntity, Window};

use super::{ManualDownloads, ModpackImport, Preview, Progress, State};
use crate::event_subscriptions::{subscribe_event, subscribe_latest};
use crate::i18n::tr;

impl ModpackImport {
    pub(crate) fn install_progress(&self) -> Option<(&str, Progress)> {
        match &self.state {
            State::Installing(preview, progress, _) => Some((preview.pack.name(), *progress)),
            _ => None,
        }
    }

    pub(crate) fn install(
        &mut self,
        service: DesktopModpacks,
        options: DownloadOptions,
        events: DesktopEvents,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let folder = match self.profile_folder(cx) {
            Ok(_) => String::from(self.folder_name.read(cx).value()),
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let previous = std::mem::replace(&mut self.state, State::Idle);
        let State::Preview(mut preview) = previous else {
            self.state = previous;
            return;
        };
        let local = preview.manual.read(cx).selected_paths();
        let handle = match Self::install_handle(&service, &mut preview, &folder, options, local) {
            Ok(handle) => handle,
            Err(error) => {
                self.error = Some(error.to_string());
                self.state = State::Preview(preview);
                cx.notify();
                return;
            }
        };
        self.start_install(preview, handle, events, window, cx);
    }

    fn install_handle(
        service: &DesktopModpacks,
        preview: &mut Preview,
        folder: &str,
        options: DownloadOptions,
        local: BTreeMap<String, PathBuf>,
    ) -> Result<ModpackInstallHandle, ModpackInstallError> {
        let Some(handle) = preview.pending.take() else {
            return service.begin_install(
                &preview.pack,
                folder,
                &preview.selected,
                preview.auto_download_restricted,
                options,
                local,
            );
        };
        if let Err(error) = handle.resume(options, local) {
            preview.pending = Some(handle);
            return Err(error);
        }
        Ok(*handle)
    }

    fn start_install(
        &mut self,
        preview: Preview,
        handle: ModpackInstallHandle,
        events: DesktopEvents,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (Some(scope), Some(terminal_id)) = (handle.scope(), handle.terminal_id()) else {
            self.error = Some(tr(cx, "modpacks.inactive").to_owned());
            self.state = State::Preview(preview);
            cx.notify();
            return;
        };
        let updates =
            subscribe_latest::<ModpackProgressEvent>(&events, scope, "modpack-install-progress");
        let (registration, terminal) = subscribe_event::<ModpackInstallTerminal>(
            &events,
            terminal_id,
            "modpack-install-settled",
        );
        let worker = handle.clone();
        cx.background_spawn(async move { run_install(worker) })
            .detach();
        self.state = State::Installing(preview, Progress::default(), handle);
        self.error = None;
        cx.spawn_in(window, async move |view, cx| {
            Self::observe_install(view, cx, updates, terminal, registration).await;
        })
        .detach();
        cx.notify();
    }

    async fn observe_install(
        view: WeakEntity<Self>,
        cx: &mut AsyncWindowContext,
        mut updates: crate::event_subscriptions::LatestSubscription<
            axlauncher_core::event::EventEnvelope<ModpackProgressEvent>,
        >,
        mut terminal: tokio::sync::mpsc::Receiver<
            axlauncher_core::event::EventEnvelope<ModpackInstallTerminal>,
        >,
        registration: axlauncher_core::event::ScopedRegistration,
    ) {
        let terminal_event = loop {
            tokio::select! {
                changed = updates.changed() => {
                    if !changed {
                        return;
                    }
                    let Some(event) = updates.latest() else {
                        continue;
                    };
                    if !Self::project_progress(&view, cx, *event.payload()) {
                        return;
                    }
                }
                event = terminal.recv() => {
                    let Some(event) = event else {
                        return;
                    };
                    break event;
                }
            }
        };
        if let Some(event) = updates.try_latest() {
            Self::project_progress(&view, cx, *event.payload());
        }
        drop(registration);
        let _ = view.update_in(cx, |view, window, cx| {
            view.finish_modpack(terminal_event.payload(), window, cx)
        });
    }

    fn project_progress(
        view: &WeakEntity<Self>,
        cx: &mut AsyncWindowContext,
        event: ModpackProgressEvent,
    ) -> bool {
        view.update_in(cx, |view, _, cx| view.update_modpack_progress(event, cx))
            .is_ok()
    }

    fn finish_modpack(
        &mut self,
        terminal: &ModpackInstallTerminal,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let State::Installing(mut preview, _, handle) =
            std::mem::replace(&mut self.state, State::Idle)
        else {
            return;
        };
        match terminal.outcome() {
            ModpackTerminalOutcome::Installed { root_data_packs } => {
                self.root_data_packs = *root_data_packs;
                ManualDownloads::replace_pending(&preview.manual, Vec::new(), cx);
            }
            ModpackTerminalOutcome::NeedsFiles { error, .. } => {
                let files = handle.manual_files();
                ManualDownloads::replace_pending(&preview.manual, files, cx);
                self.error = error.clone();
                preview.pending = Some(Box::new(handle));
                self.state = State::Preview(preview);
            }
            ModpackTerminalOutcome::Failed { reason } => {
                ManualDownloads::replace_pending(&preview.manual, Vec::new(), cx);
                self.error = Some(reason.clone());
                self.state = State::Preview(preview);
            }
            ModpackTerminalOutcome::Cancelled => {
                ManualDownloads::replace_pending(&preview.manual, Vec::new(), cx);
                self.error = Some(tr(cx, "modpacks.progress.cancelled").to_owned());
                self.state = State::Preview(preview);
            }
        }
        self.focus_modpack(window, cx);
    }

    fn update_modpack_progress(&mut self, event: ModpackProgressEvent, cx: &mut Context<'_, Self>) {
        if let State::Installing(_, progress, _) = &mut self.state
            && progress.update(event)
        {
            cx.notify();
        }
    }
}

fn run_install(handle: ModpackInstallHandle) {
    if let Err(error) = handle.run() {
        tracing::error!(%error, "modpack install handle was not running");
    }
}
