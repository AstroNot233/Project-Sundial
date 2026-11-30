// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::{Duration, Instant};

use tokio::sync::mpsc;

const FIRST_BATCH: usize = 16;
const MAX_BATCH: usize = 100;
const FLUSH_DELAY: Duration = Duration::from_secs(1);

pub(super) struct Batcher<T> {
    pending: Vec<T>,
    limit: usize,
    deadline: Option<Instant>,
}

impl<T> Batcher<T> {
    pub(super) fn new() -> Self {
        Self {
            pending: Vec::new(),
            limit: FIRST_BATCH,
            deadline: None,
        }
    }

    fn push(&mut self, item: T, now: Instant) {
        self.deadline.get_or_insert(now + FLUSH_DELAY);
        self.pending.push(item);
    }

    fn ready(&self, now: Instant) -> bool {
        self.pending.len() >= self.limit || self.deadline.is_some_and(|deadline| now >= deadline)
    }

    fn take(&mut self) -> Vec<T> {
        self.limit = MAX_BATCH;
        self.deadline = None;
        std::mem::take(&mut self.pending)
    }

    pub(super) async fn receive(&mut self, inbox: &mut mpsc::UnboundedReceiver<T>) -> Vec<T> {
        while !self.ready(Instant::now())
            && let Some(item) = self.next(inbox).await
        {
            self.push(item, Instant::now());
        }
        self.take()
    }

    async fn next(&self, inbox: &mut mpsc::UnboundedReceiver<T>) -> Option<T> {
        match self.deadline {
            Some(deadline) => tokio::time::timeout_at(deadline.into(), inbox.recv())
                .await
                .ok()
                .flatten(),
            None => inbox.recv().await,
        }
    }
}

#[cfg(test)]
#[path = "../../../../../../tests/apps/core/src/desktop/events/content/batches.rs"]
mod tests;
