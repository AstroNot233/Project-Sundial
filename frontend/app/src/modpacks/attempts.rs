// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;

use axlauncher_core::desktop::{
    downloads::TaskId,
    events::DesktopEvents,
    modpacks::{ModpackClient, ModpackRequest, ModpackTerminalOutcome},
    settings::DownloadOptions,
};
use axlauncher_ui::{Context, EventEmitter};

use super::view::ManualDownloads;

mod state;
mod watch;

pub(super) use state::Attempt;
use state::Phase;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct AttemptKey(u64);

pub(crate) enum AttemptEvent {
    Changed(AttemptKey),
    Finished(AttemptKey, ModpackTerminalOutcome),
}

/// Session owner of modpack commands, watchers and suspended staging leases.
pub(crate) struct ModpackAttempts {
    client: ModpackClient,
    next_key: u64,
    attempts: BTreeMap<AttemptKey, Attempt>,
}

impl EventEmitter<AttemptEvent> for ModpackAttempts {}

impl ModpackAttempts {
    pub(crate) fn new(client: ModpackClient) -> Self {
        Self {
            client,
            next_key: 0,
            attempts: BTreeMap::new(),
        }
    }

    pub(crate) fn submit(
        &mut self,
        request: ModpackRequest,
        events: &DesktopEvents,
        cx: &mut Context<'_, Self>,
    ) -> AttemptKey {
        self.next_key += 1;
        let key = AttemptKey(self.next_key);
        let attempt = self.start(key, request, events, (None, None), cx);
        self.attempts.insert(key, attempt);
        self.changed(key, cx);
        key
    }

    pub(crate) fn by_task(&self, id: TaskId) -> Option<AttemptKey> {
        self.iter()
            .find_map(|(key, attempt)| (attempt.task == Some(id)).then_some(key))
    }

    pub(super) fn get(&self, key: AttemptKey) -> Option<&Attempt> {
        self.attempts.get(&key)
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = (AttemptKey, &Attempt)> {
        self.attempts
            .iter()
            .rev()
            .map(|(&key, attempt)| (key, attempt))
    }

    pub(super) fn set_folder(&mut self, key: AttemptKey, folder: String) {
        if let Some(attempt) = self
            .attempts
            .get_mut(&key)
            .filter(|attempt| attempt.resume().is_some())
        {
            attempt.folder = folder;
        }
    }

    pub(super) fn supply_files(
        &mut self,
        key: AttemptKey,
        folder: String,
        options: DownloadOptions,
        events: &DesktopEvents,
        cx: &mut Context<'_, Self>,
    ) {
        self.set_folder(key, folder);
        self.resume(key, options, events, false, cx);
    }

    pub(crate) fn skip_files(
        &mut self,
        key: AttemptKey,
        options: DownloadOptions,
        events: &DesktopEvents,
        cx: &mut Context<'_, Self>,
    ) {
        self.resume(key, options, events, true, cx);
    }

    fn resume(
        &mut self,
        key: AttemptKey,
        options: DownloadOptions,
        events: &DesktopEvents,
        skip_manual: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(attempt) = self.get(key).filter(|attempt| !attempt.picking(cx)) else {
            return;
        };
        let Some(resume) = attempt.resume().cloned() else {
            return;
        };
        let folder = attempt.folder.clone();
        let manual = attempt.manual().cloned();
        let task = attempt.task;
        let request = if skip_manual {
            ModpackRequest::skip_manual(resume, folder, options)
        } else {
            let local = manual
                .as_ref()
                .map(|manual| manual.read(cx).selected_paths())
                .unwrap_or_default();
            ModpackRequest::resume(resume, folder, options, local)
        };
        let attempt = self.start(key, request, events, (task, manual), cx);
        self.attempts.insert(key, attempt);
        self.changed(key, cx);
    }

    pub(crate) fn abandon(&mut self, key: AttemptKey, cx: &mut Context<'_, Self>) {
        if self
            .get(key)
            .is_some_and(|attempt| attempt.resume().is_some() && !attempt.picking(cx))
        {
            self.attempts.remove(&key);
            self.finished(key, ModpackTerminalOutcome::Cancelled, cx);
        }
    }

    pub(super) fn dismiss(&mut self, key: AttemptKey, cx: &mut Context<'_, Self>) {
        if self
            .get(key)
            .is_some_and(|attempt| matches!(attempt.phase, Phase::Finished(_)))
        {
            self.attempts.remove(&key);
            self.changed(key, cx);
        }
    }

    pub(super) fn cancel(&self, key: AttemptKey) {
        if let Some(Phase::Running { cancellation, .. }) =
            self.get(key).map(|attempt| &attempt.phase)
        {
            cancellation.cancel();
        }
    }

    pub(crate) fn clear(&mut self, cx: &mut Context<'_, Self>) {
        self.attempts.clear();
        cx.notify();
    }

    fn changed(&self, key: AttemptKey, cx: &mut Context<'_, Self>) {
        cx.emit(AttemptEvent::Changed(key));
        cx.notify();
    }

    fn finished(
        &self,
        key: AttemptKey,
        outcome: ModpackTerminalOutcome,
        cx: &mut Context<'_, Self>,
    ) {
        cx.emit(AttemptEvent::Finished(key, outcome));
        cx.notify();
    }
}

#[cfg(test)]
#[path = "../../../../tests/frontend/app/src/modpacks/attempts.rs"]
mod tests;
