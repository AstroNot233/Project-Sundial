// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{HashSet, VecDeque};

use axlauncher_scheduler::{EventId, SchedulerError};

/// Pending and recent event ids for bounded idempotency.
#[derive(Default)]
pub(crate) struct IdWindow {
    pending: HashSet<EventId>,
    recent: HashSet<EventId>,
    order: VecDeque<EventId>,
    limit: usize,
}

impl IdWindow {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            pending: HashSet::new(),
            recent: HashSet::new(),
            order: VecDeque::new(),
            limit: limit.max(1),
        }
    }

    pub(crate) fn begin(&mut self, id: EventId) -> Result<(), SchedulerError> {
        if self.pending.contains(&id) || self.recent.contains(&id) {
            return Err(SchedulerError::Duplicate);
        }
        self.pending.insert(id);
        Ok(())
    }

    pub(crate) fn abandoned(&mut self, id: EventId) {
        self.pending.remove(&id);
    }

    pub(crate) fn finish(&mut self, id: EventId) {
        self.pending.remove(&id);
        if self.order.len() == self.limit
            && let Some(evicted) = self.order.pop_front()
        {
            self.recent.remove(&evicted);
        }
        self.order.push_back(id);
        self.recent.insert(id);
    }
}
