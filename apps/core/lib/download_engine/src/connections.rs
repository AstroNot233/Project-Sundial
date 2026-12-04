// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Shares connection capacity between game downloads and modpack payloads.

use std::num::NonZeroUsize;
use std::sync::{Mutex, MutexGuard, PoisonError};

use axlauncher_download_spi::DownloadMode;
use tokio::sync::{Mutex as AsyncMutex, Notify};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lane {
    Regular,
    Modpack,
}

impl Lane {
    pub(crate) fn for_mode(mode: DownloadMode) -> Self {
        match mode {
            DownloadMode::ModpackFile => Self::Modpack,
            _ => Self::Regular,
        }
    }

    const fn other(self) -> Self {
        match self {
            Self::Regular => Self::Modpack,
            Self::Modpack => Self::Regular,
        }
    }
}

pub(crate) struct Connections {
    queues: [AsyncMutex<()>; 2],
    changed: Notify,
    state: Mutex<State>,
}

struct State {
    limit: usize,
    active: usize,
    waiting: [bool; 2],
    next: Lane,
}

impl Connections {
    pub(crate) fn new(limit: NonZeroUsize) -> Self {
        Self {
            queues: Default::default(),
            changed: Notify::new(),
            state: Mutex::new(State {
                limit: limit.get(),
                active: 0,
                waiting: [false; 2],
                next: Lane::Regular,
            }),
        }
    }

    pub(crate) fn usage(&self) -> (usize, usize) {
        let state = self.state();
        (state.active, state.limit)
    }

    pub(crate) fn set_limit(&self, limit: NonZeroUsize) {
        self.state().limit = limit.get();
        self.changed.notify_waiters();
    }

    pub(crate) async fn acquire(&self, lane: Lane) -> ConnectionLease<'_> {
        // Only each lane's FIFO head competes for the next shared slot.
        let _queue_head = self.queues[lane as usize].lock().await;
        let _head = QueueHead::new(self, lane);
        let mut changed = self.changed.notified();
        while !self.try_acquire(lane) {
            changed.await;
            changed = self.changed.notified();
        }
        ConnectionLease(self)
    }

    fn try_acquire(&self, lane: Lane) -> bool {
        let mut state = self.state();
        if state.active >= state.limit || (state.next != lane && state.waiting[state.next as usize])
        {
            return false;
        }
        state.active += 1;
        state.next = lane.other();
        true
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct QueueHead<'a>(&'a Connections, Lane);

impl<'a> QueueHead<'a> {
    fn new(connections: &'a Connections, lane: Lane) -> Self {
        connections.state().waiting[lane as usize] = true;
        Self(connections, lane)
    }
}

impl Drop for QueueHead<'_> {
    fn drop(&mut self) {
        self.0.state().waiting[self.1 as usize] = false;
        self.0.changed.notify_waiters();
    }
}

pub(crate) struct ConnectionLease<'a>(&'a Connections);

impl Drop for ConnectionLease<'_> {
    fn drop(&mut self) {
        self.0.state().active -= 1;
        self.0.changed.notify_waiters();
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/lib/download_engine/src/connections.rs"]
mod tests;
