// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::path::PathBuf;

use axlauncher_core::desktop::{
    downloads::TaskId,
    events::DesktopEvents,
    modpacks::{
        DesktopModpacks, ModpackInstallError, ModpackInstallHandle, ModpackInstallTerminal,
        ModpackProgressEvent, ModpackTerminalOutcome,
    },
    settings::DownloadOptions,
};
use axlauncher_core::event::EventEnvelope;
use axlauncher_ui::{AppContext, AsyncWindowContext, Context, WeakEntity, Window};

use super::{ManualDownloads, ModpackImport, Preview, Progress, State};
use crate::event_subscriptions::{LatestSubscription, subscribe_event, subscribe_latest};
use crate::i18n::tr;

enum InstallSignal {
    Progress(ModpackProgressEvent),
    Terminal(EventEnvelope<ModpackInstallTerminal>),
    Closed,
}

struct InstallStep {
    terminal: Option<EventEnvelope<ModpackInstallTerminal>>,
    stop: bool,
}

impl ModpackImport {
    pub(crate) fn skip_manual_files(
        &mut self,
        id: TaskId,
        options: DownloadOptions,
        events: DesktopEvents,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.owns_pending(id) {
            return;
        }
        let folder = self.folder_name.read(cx).value();
        let State::Preview(mut preview) = std::mem::replace(&mut self.state, State::Idle) else {
            return;
        };
        let Some(handle) = preview.pending.take() else {
            self.state = State::Preview(preview);
            return;
        };
        match handle.skip_manual_and_resume(folder.as_ref(), options) {
            Ok(()) => self.start_install(preview, *handle, events, window, cx),
            Err(error) => {
                self.error = Some(error.to_string());
                preview.pending = Some(handle);
                self.state = State::Preview(preview);
                cx.notify();
            }
        }
    }

    pub(crate) fn abandon_download(
        &mut self,
        id: TaskId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.owns_pending(id) || self.manual_picker_open(cx) {
            return;
        }
        let State::Preview(preview) = &mut self.state else {
            return;
        };
        if let Some(handle) = preview.pending.take() {
            handle.cancel();
        }
        ManualDownloads::replace_pending(&preview.manual, Vec::new(), cx);
        self.error = Some(tr(cx, "modpacks.progress.cancelled").to_owned());
        self.focus_modpack(window, cx);
    }

    fn owns_pending(&self, id: TaskId) -> bool {
        matches!(&self.state, State::Preview(preview) if preview.pending.as_ref().is_some_and(|pending| pending.task_id() == id))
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
        let destination = (&*folder, self.destination.selected(cx));
        let handle = match Self::install_handle(&service, &mut preview, destination, options, local)
        {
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
        destination: (
            &str,
            Option<axlauncher_core::desktop::settings::MinecraftRoot>,
        ),
        options: DownloadOptions,
        local: BTreeMap<String, PathBuf>,
    ) -> Result<ModpackInstallHandle, ModpackInstallError> {
        let Some(handle) = preview.pending.take() else {
            return service.begin_install(
                &preview.pack,
                destination,
                &preview.selected,
                preview.auto_download_restricted,
                options,
                local,
            );
        };
        if let Err(error) = handle.resume(destination.0, options, local) {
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
        mut updates: LatestSubscription<EventEnvelope<ModpackProgressEvent>>,
        mut terminal: tokio::sync::mpsc::Receiver<EventEnvelope<ModpackInstallTerminal>>,
        registration: axlauncher_core::event::ScopedRegistration,
    ) {
        let mut updates_open = true;
        let terminal_event = loop {
            let step = Self::handle_install_signal(
                &view,
                cx,
                next_install_signal(&mut updates, &mut updates_open, &mut terminal).await,
            );
            match (step.terminal, step.stop) {
                (Some(event), _) => break event,
                (None, true) => return,
                (None, false) => continue,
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

    fn handle_install_signal(
        view: &WeakEntity<Self>,
        cx: &mut AsyncWindowContext,
        signal: InstallSignal,
    ) -> InstallStep {
        match signal {
            InstallSignal::Progress(event) => {
                let keep_open = Self::project_progress(view, cx, event);
                InstallStep {
                    terminal: None,
                    stop: !keep_open,
                }
            }
            InstallSignal::Terminal(event) => InstallStep {
                terminal: Some(event),
                stop: false,
            },
            InstallSignal::Closed => {
                Self::interrupt_install(view, cx);
                InstallStep {
                    terminal: None,
                    stop: true,
                }
            }
        }
    }

    fn interrupt_install(view: &WeakEntity<Self>, cx: &mut AsyncWindowContext) {
        let _ = view.update_in(cx, |view, _, cx| view.abort_modpack(cx));
    }

    fn abort_modpack(&mut self, cx: &mut Context<'_, Self>) {
        let State::Installing(preview, _, handle) = std::mem::replace(&mut self.state, State::Idle)
        else {
            return;
        };
        handle.cancel();
        ManualDownloads::replace_pending(&preview.manual, Vec::new(), cx);
        self.error = Some(tr(cx, "modpacks.progress.interrupted").to_owned());
        self.state = State::Preview(preview);
        cx.notify();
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

async fn next_install_signal(
    updates: &mut LatestSubscription<EventEnvelope<ModpackProgressEvent>>,
    updates_open: &mut bool,
    terminal: &mut tokio::sync::mpsc::Receiver<EventEnvelope<ModpackInstallTerminal>>,
) -> InstallSignal {
    loop {
        if !*updates_open {
            return terminal
                .recv()
                .await
                .map_or(InstallSignal::Closed, InstallSignal::Terminal);
        }
        tokio::select! {
            changed = updates.changed() => {
                if !changed {
                    *updates_open = false;
                    continue;
                }
                let Some(event) = updates.latest() else {
                    continue;
                };
                return InstallSignal::Progress(*event.payload());
            }
            event = terminal.recv() => {
                return event.map_or(InstallSignal::Closed, InstallSignal::Terminal);
            }
        }
    }
}

fn run_install(handle: ModpackInstallHandle) {
    if let Err(error) = handle.run() {
        tracing::error!(%error, "modpack install handle was not running");
    }
}
