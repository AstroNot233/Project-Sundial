// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::content::{ContentError, ContentList};
use axlauncher_ui::Context;

use super::{ContentIndexDebug, PanelError};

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
            Ok(list) if self.revision.apply(generation, &list) => {
                self.error = self
                    .error
                    .take()
                    .filter(|error| !matches!(error, PanelError::List));
                self.selected.prune(&list.entries);
                self.entries = list.entries.into();
            }
            Err(_) => self.error = Some(PanelError::List),
            _ => return,
        }
        cx.notify();
    }
}
