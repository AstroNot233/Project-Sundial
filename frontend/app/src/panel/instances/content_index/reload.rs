// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use crate::event_subscriptions::subscribe_event;
use axlauncher_core::desktop::content::{
    ContentError, ContentInstance, ContentList, ContentMaintenanceCompleted, ContentRefreshEvent,
    ContentRefreshTerminal, DesktopContent, RefreshMode, RefreshOutcome, RefreshTicket,
};
use axlauncher_core::desktop::events::EventView;
use axlauncher_ui::{AsyncApp, Context, WeakEntity};

use super::{ContentIndexDebug, PanelError, TerminalWatch};

#[derive(Default)]
pub(super) struct Revision {
    generation: u64,
    requested: u64,
    applied: Option<u64>,
    pending: Option<u64>,
}

impl Revision {
    pub(super) fn reset(&mut self) {
        let generation = self.generation + 1;
        *self = Self {
            generation,
            ..Self::default()
        };
    }

    pub(super) fn requested(&self) -> u64 {
        self.requested
    }

    pub(super) fn request(&mut self, requested: u64, in_flight: bool) -> Option<u64> {
        self.requested = self.requested.max(requested);
        if !in_flight {
            self.generation += 1;
            return Some(self.generation);
        }
        let pending = self.pending.unwrap_or(requested);
        // Zero keeps an unconditional reload queued, even after a matching result.
        self.pending = Some(if pending == 0 || requested == 0 {
            0
        } else {
            pending.max(requested)
        });
        None
    }

    fn current(&self, generation: u64) -> bool {
        generation == self.generation
    }

    pub(super) fn accepts(&self, generation: u64, list: &ContentList) -> bool {
        self.current(generation) && list.revision >= self.requested
    }

    pub(super) fn apply(&mut self, generation: u64, list: &ContentList) -> bool {
        if !self.accepts(generation, list) {
            return false;
        }
        self.applied = Some(list.revision);
        true
    }

    pub(super) fn needs(&self, revision: u64) -> bool {
        self.applied.is_none_or(|applied| applied < revision)
    }

    pub(super) fn next(&mut self) -> Option<u64> {
        self.pending
            .take()
            .filter(|&revision| revision == 0 || self.needs(revision))
    }
}

impl ContentIndexDebug {
    pub(super) fn reload(&mut self, revision: u64, cx: &mut Context<'_, Self>) {
        if revision == 0 || revision > self.revision.requested() {
            self.request_list(revision, cx);
        }
    }

    pub(super) fn reload_terminal(&mut self, revision: u64, cx: &mut Context<'_, Self>) {
        if self.revision.needs(revision) {
            self.request_list(revision, cx);
        }
    }

    fn request_list(&mut self, revision: u64, cx: &mut Context<'_, Self>) {
        let Some((service, instance)) = self.selection() else {
            return;
        };
        let (service, instance) = (service.clone(), instance.clone());
        let Some(generation) = self.revision.request(revision, self.list_task.is_some()) else {
            return;
        };
        self.list_task = Some(cx.spawn(async move |panel, cx| {
            let result = service.list(&instance).await;
            let _ = panel.update(cx, |panel, cx| panel.finish_list(generation, result, cx));
        }));
    }

    fn finish_list(
        &mut self,
        generation: u64,
        result: Result<ContentList, ContentError>,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.revision.current(generation) {
            return;
        }
        self.list_task = None;
        self.apply_list(generation, result, cx);
        if let Some(next) = self.revision.next() {
            self.request_list(next, cx);
        }
    }

    pub(super) fn apply_list(
        &mut self,
        generation: u64,
        result: Result<ContentList, ContentError>,
        cx: &mut Context<'_, Self>,
    ) {
        match result {
            Ok(list) if self.revision.accepts(generation, &list) => {
                self.apply_snapshot(generation, list, cx);
            }
            Err(_) => self.error = Some(PanelError::List),
            _ => return,
        }
        cx.notify();
    }

    fn apply_snapshot(&mut self, generation: u64, list: ContentList, cx: &mut Context<'_, Self>) {
        let running = self.running_refresh();
        let refreshing = self.active.or(running).or(list.refresh).is_some();
        if !refreshing || self.entries.is_empty() {
            self.revision.apply(generation, &list);
            self.error = self
                .error
                .take()
                .filter(|error| !matches!(error, PanelError::List));
            self.selected.prune(&list.entries);
            self.entries = list.entries.into();
        }
        if let Some(ticket) = running {
            self.watch(ticket, cx);
        }
        if refreshing && self.active.is_none() {
            self.reload(0, cx);
            return;
        }
        self.refresh_on_open(list.needs_refresh, cx);
    }

    fn refresh_on_open(&mut self, needs_refresh: bool, cx: &mut Context<'_, Self>) {
        if !std::mem::take(&mut self.auto_refresh_pending)
            || !needs_refresh
            || self.active.is_some()
        {
            return;
        }
        self.refresh(RefreshMode::Normal, cx);
    }
}

impl ContentIndexDebug {
    pub(super) fn follow_running(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(ticket) = self.running_refresh() {
            self.watch(ticket, cx);
        }
    }

    fn running_refresh(&self) -> Option<RefreshTicket> {
        let (service, instance) = self.selection()?;
        service.running(instance)
    }

    pub(super) fn selection(&self) -> Option<(&DesktopContent, &ContentInstance)> {
        self.service.as_ref().zip(self.instance.as_ref())
    }

    pub(super) fn refresh(&mut self, mode: RefreshMode, cx: &mut Context<'_, Self>) {
        self.auto_refresh_pending = false;
        let Some((service, instance)) = self.selection() else {
            return;
        };
        let ticket = service.refresh(instance, mode);
        self.error = None;
        self.terminal = None;
        match ticket {
            Ok(ticket) => self.watch(ticket, cx),
            Err(error) => self.error = Some(PanelError::Admission(error)),
        }
        cx.notify();
    }

    pub(super) fn watch(&mut self, ticket: RefreshTicket, cx: &mut Context<'_, Self>) {
        if self
            .terminal_watch
            .as_ref()
            .is_some_and(|watch| watch.ticket == ticket)
        {
            return;
        }
        self.terminal_watch = None;
        let (registration, mut settled) = subscribe_event::<ContentRefreshTerminal>(
            &self.events,
            ticket.terminal,
            "content-index-terminal",
        );
        self.active = Some(ticket);
        let task = cx.spawn(async move |panel, cx| {
            Self::apply_terminal(panel, cx, ticket, settled.recv().await);
        });
        self.terminal_watch = Some(TerminalWatch {
            ticket,
            _registration: registration,
            _task: task,
        });
        if self.running_refresh() != Some(ticket) {
            self.active = None;
            self.reload(0, cx);
        }
    }

    pub(super) fn sample(
        &mut self,
        event: &EventView<ContentRefreshEvent>,
        cx: &mut Context<'_, Self>,
    ) {
        let sample = *event.payload();
        if self.scope != Some(event.scope())
            || sample.revision <= self.revision.requested()
            || self
                .progress
                .is_some_and(|progress| sample.revision <= progress.revision)
        {
            return;
        }
        if self.active.is_none() {
            self.follow_running(cx);
        }
        if self.active.map(|ticket| ticket.terminal) != Some(sample.terminal) {
            return;
        }
        self.progress = Some(sample);
        cx.notify();
    }

    pub(super) fn maintenance_completed(
        &mut self,
        event: &EventView<ContentMaintenanceCompleted>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.scope == Some(event.scope()) {
            self.reload(event.payload().revision(), cx);
        }
    }

    fn settled(
        &mut self,
        ticket: RefreshTicket,
        terminal: ContentRefreshTerminal,
        cx: &mut Context<'_, Self>,
    ) {
        if self.scope != Some(terminal.subject)
            || self.active.is_some_and(|active| active != ticket)
        {
            return;
        }
        self.active = None;
        self.terminal_watch = None;
        self.progress = None;
        self.terminal = Some(terminal);
        match terminal.outcome {
            RefreshOutcome::Completed(_) => self.reload_terminal(terminal.revision, cx),
            _ => self.reload(0, cx),
        }
        cx.notify();
    }

    fn apply_terminal(
        panel: WeakEntity<ContentIndexDebug>,
        cx: &mut AsyncApp,
        ticket: RefreshTicket,
        event: Option<EventView<ContentRefreshTerminal>>,
    ) {
        let Some(event) = event else {
            return;
        };
        if let Err(error) =
            panel.update(cx, |panel, cx| panel.settled(ticket, *event.payload(), cx))
        {
            tracing::debug!(%error, "content refresh settled after the panel closed");
        }
    }
}
