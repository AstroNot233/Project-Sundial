// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::bootstrap::DataRoot;
use axlauncher_core::desktop::{
    events::DesktopEvents,
    modpacks::{ModpackRequest, ModpackTerminalOutcome},
    settings::DownloadOptions,
};
use axlauncher_ui::{App, Context, Entity, Window};

use super::{ModpackImport, State};
use crate::i18n::tr;
use crate::modpacks::attempts::{Attempt, AttemptEvent, AttemptKey, ModpackAttempts};

impl ModpackImport {
    pub(crate) fn install(
        &mut self,
        data: DataRoot,
        options: DownloadOptions,
        events: &DesktopEvents,
        cx: &mut Context<'_, Self>,
    ) {
        if self.is_running(cx) || self.manual_picker_open(cx) {
            return;
        }
        let State::Preview(preview) = &mut self.state else {
            return;
        };
        let folder = self.folder_name.read(cx).value().to_string();
        if let Some(key) = preview.attempt {
            self.supply_files(key, folder, options, events, cx);
            return;
        }
        let request = ModpackRequest::install(
            data,
            preview.pack.clone(),
            preview.selected.clone(),
            preview.auto_download_restricted,
            folder,
            options,
            self.destination.selected(cx),
        );
        preview.attempt = Some(
            self.attempts
                .update(cx, |attempts, cx| attempts.submit(request, events, cx)),
        );
    }

    fn supply_files(
        &self,
        key: AttemptKey,
        folder: String,
        options: DownloadOptions,
        events: &DesktopEvents,
        cx: &mut Context<'_, Self>,
    ) {
        self.attempts.update(cx, |attempts, cx| {
            attempts.supply_files(key, folder, options, events, cx);
        });
    }

    pub(super) fn active_attempt<'a>(&self, cx: &'a App) -> Option<&'a Attempt> {
        self.attempts.read(cx).get(self.attempt_key()?)
    }

    pub(super) fn is_running(&self, cx: &App) -> bool {
        self.active_attempt(cx)
            .and_then(Attempt::progress)
            .is_some()
    }

    pub(super) fn attempt_key(&self) -> Option<AttemptKey> {
        match &self.state {
            State::Preview(preview) => preview.attempt,
            _ => None,
        }
    }

    pub(super) fn edit_folder(
        &mut self,
        folder: Entity<axlauncher_ui::InputState>,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(key) = self.attempt_key() {
            let name = folder.read(cx).value().to_string();
            self.attempts
                .update(cx, |attempts, _| attempts.set_folder(key, name));
        }
        cx.notify();
    }

    pub(super) fn attempt_event(
        &mut self,
        _: &Entity<ModpackAttempts>,
        event: &AttemptEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = match event {
            AttemptEvent::Changed(key) | AttemptEvent::Finished(key, _) => *key,
        };
        if self.attempt_key() != Some(key) {
            return;
        }
        if let AttemptEvent::Finished(_, outcome) = event {
            self.show_outcome(key, outcome, window, cx);
            return;
        }
        if self.is_running(cx) {
            self.error = None;
        }
        cx.notify();
    }

    fn show_outcome(
        &mut self,
        key: AttemptKey,
        outcome: &ModpackTerminalOutcome,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match outcome {
            ModpackTerminalOutcome::Installed {
                root_data_packs, ..
            } => {
                self.root_data_packs = *root_data_packs;
                self.state = State::Idle;
            }
            ModpackTerminalOutcome::NeedsOptions { .. } => return,
            ModpackTerminalOutcome::NeedsFiles { error, .. } => {
                self.error = self
                    .active_attempt(cx)
                    .and_then(Attempt::error)
                    .map(str::to_owned)
                    .or_else(|| error.clone());
                self.focus_modpack(window, cx);
                return;
            }
            ModpackTerminalOutcome::Failed { reason } => self.error = Some(reason.clone()),
            ModpackTerminalOutcome::Cancelled => {
                self.error = Some(tr(cx, "modpacks.progress.cancelled").to_owned())
            }
        }
        if let State::Preview(preview) = &mut self.state {
            preview.attempt = None;
        }
        self.attempts
            .update(cx, |attempts, cx| attempts.dismiss(key, cx));
        self.focus_modpack(window, cx);
    }
}
