// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};

use axlauncher_core::desktop::{
    content_catalog::Provider,
    downloads::TaskId,
    events::DesktopEvents,
    instance_model::InstanceId,
    modpacks::{ModpackClient, ModpackRequest, ModpackTerminalOutcome, ReviewDecision},
    settings::DownloadOptions,
};
use axlauncher_ui::{Context, EventEmitter};

use super::ManualDownloads;

mod state;
mod watch;

pub(crate) use state::{Attempt, Phase};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct AttemptKey(u64);

#[derive(Clone)]
pub(crate) struct DiscoverPack {
    pub(crate) provider: Provider,
    pub(crate) project_id: String,
    pub(crate) version_id: Option<String>,
    pub(crate) name: String,
    pub(crate) destination: Option<axlauncher_core::desktop::settings::MinecraftRoot>,
}

#[derive(Clone)]
pub(crate) struct UpgradeAttempt {
    pub(crate) instance: InstanceId,
    pub(crate) name: String,
    pub(crate) version: String,
}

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
    pub(crate) fn inspector(&self) -> ModpackClient {
        self.client.clone()
    }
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

    pub(crate) fn get(&self, key: AttemptKey) -> Option<&Attempt> {
        self.attempts.get(&key)
    }

    pub(crate) fn catalog_pending(&self, pack: &DiscoverPack) -> bool {
        self.iter().any(|(_, attempt)| {
            active_catalog(attempt).is_some_and(|started| catalog_conflicts(started, pack))
        })
    }

    pub(crate) fn pending_catalog_folders<'a>(
        &'a self,
        destination: Option<&'a axlauncher_core::desktop::settings::MinecraftRoot>,
    ) -> impl Iterator<Item = &'a str> {
        self.iter()
            .filter(move |(_, attempt)| {
                active_catalog(attempt).is_some_and(|pack| pack.destination.as_ref() == destination)
            })
            .map(|(_, attempt)| attempt.folder.as_str())
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (AttemptKey, &Attempt)> {
        self.attempts
            .iter()
            .rev()
            .map(|(&key, attempt)| (key, attempt))
    }

    pub(crate) fn submit_catalog(
        &mut self,
        origin: DiscoverPack,
        request: ModpackRequest,
        events: &DesktopEvents,
        cx: &mut Context<'_, Self>,
    ) -> AttemptKey {
        let key = self.submit(request, events, cx);
        if let Some(attempt) = self.attempts.get_mut(&key) {
            attempt.discover = Some(origin);
        }
        key
    }

    pub(crate) fn submit_local(
        &mut self,
        name: String,
        request: ModpackRequest,
        events: &DesktopEvents,
        cx: &mut Context<'_, Self>,
    ) -> AttemptKey {
        let key = self.submit(request, events, cx);
        if let Some(attempt) = self.attempts.get_mut(&key) {
            attempt.import_name = Some(name);
        }
        key
    }

    pub(crate) fn submit_upgrade(
        &mut self,
        origin: UpgradeAttempt,
        request: ModpackRequest,
        events: &DesktopEvents,
        cx: &mut Context<'_, Self>,
    ) {
        let key = self.submit(request, events, cx);
        if let Some(attempt) = self.attempts.get_mut(&key) {
            attempt.upgrade = Some(origin);
        }
    }

    pub(crate) fn reviewing(
        &mut self,
        key: AttemptKey,
        decision: Option<ReviewDecision>,
        options: DownloadOptions,
        events: &DesktopEvents,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(attempt) = self.get(key) else {
            return;
        };
        let Phase::Review { resume, .. } = &attempt.phase else {
            return;
        };
        let folder = attempt.folder.clone();
        let request = match decision {
            Some(decision) => {
                ModpackRequest::confirm_review(resume.clone(), decision, folder, options)
            }
            None => ModpackRequest::edit_upgrade_options(resume.clone(), folder, options),
        };
        self.restart(key, request, events, cx);
    }

    pub(crate) fn set_options(
        &mut self,
        key: AttemptKey,
        selected: BTreeSet<String>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(Attempt {
            phase:
                Phase::NeedsOptions {
                    options,
                    selected: current,
                    ..
                },
            ..
        }) = self.attempts.get_mut(&key)
        else {
            return;
        };
        *current = selected
            .into_iter()
            .filter(|id| options.iter().any(|option| option.id() == id))
            .collect();
        self.changed(key, cx);
    }

    pub(crate) fn toggle_option(
        &mut self,
        key: AttemptKey,
        id: &str,
        checked: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(Phase::NeedsOptions { selected, .. }) =
            self.get(key).map(|attempt| &attempt.phase)
        else {
            return;
        };
        let mut selected = selected.clone();
        if checked {
            selected.insert(id.to_owned());
        } else {
            selected.remove(id);
        }
        self.set_options(key, selected, cx);
    }

    pub(crate) fn continue_options(
        &mut self,
        key: AttemptKey,
        options: DownloadOptions,
        events: &DesktopEvents,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(attempt) = self.get(key) else {
            return;
        };
        let Phase::NeedsOptions {
            resume, selected, ..
        } = &attempt.phase
        else {
            return;
        };
        let request = ModpackRequest::choose_options(
            resume.clone(),
            selected.clone(),
            attempt.folder.clone(),
            options,
        );
        self.restart(key, request, events, cx);
    }

    pub(crate) fn continue_files(
        &mut self,
        key: AttemptKey,
        options: DownloadOptions,
        events: &DesktopEvents,
        cx: &mut Context<'_, Self>,
    ) {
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
        if matches!(
            attempt.phase,
            Phase::NeedsOptions { .. } | Phase::Review { .. }
        ) || (skip_manual && resume.is_upgrade())
        {
            return;
        }
        let folder = attempt.folder.clone();
        let manual = attempt.manual().cloned();
        let request = if skip_manual {
            ModpackRequest::skip_manual(resume, folder, options)
        } else {
            let local = manual
                .as_ref()
                .map(|manual| manual.read(cx).selected_paths())
                .unwrap_or_default();
            ModpackRequest::resume(resume, folder, options, local)
        };
        self.restart(key, request, events, cx);
    }

    fn restart(
        &mut self,
        key: AttemptKey,
        request: ModpackRequest,
        events: &DesktopEvents,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(previous) = self.get(key) else {
            return;
        };
        let mut attempt = self.start(
            key,
            request,
            events,
            (previous.task, previous.manual().cloned()),
            cx,
        );
        attempt.discover = previous.discover.clone();
        attempt.import_name = previous.import_name.clone();
        attempt.upgrade = previous.upgrade.clone();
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

    pub(crate) fn dismiss(&mut self, key: AttemptKey, cx: &mut Context<'_, Self>) {
        if self
            .get(key)
            .is_some_and(|attempt| matches!(attempt.phase, Phase::Finished))
        {
            self.attempts.remove(&key);
            self.changed(key, cx);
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

fn active_catalog(attempt: &Attempt) -> Option<&DiscoverPack> {
    if matches!(attempt.phase, Phase::Finished) {
        return None;
    }
    attempt.discover.as_ref()
}

fn catalog_conflicts(started: &DiscoverPack, requested: &DiscoverPack) -> bool {
    started.provider == requested.provider
        && started.project_id == requested.project_id
        && (started.version_id.is_none()
            || requested.version_id.is_none()
            || started.version_id == requested.version_id)
}

#[cfg(test)]
#[path = "../../../../tests/frontend/app/src/modpacks/attempts.rs"]
mod tests;
