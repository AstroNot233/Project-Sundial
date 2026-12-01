// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::atomic::{AtomicBool, AtomicU64};

/// Process-local sink counters shared by the layer and the writer thread.
#[derive(Debug, Default)]
pub(super) struct SinkCounters {
    pub written: AtomicU64,
    pub dropped_queue_full: AtomicU64,
    pub dropped_io: AtomicU64,
    pub throttled: AtomicU64,
    pub rejected_after_shutdown: AtomicU64,
    pub shutdown: AtomicBool,
    pub dead: AtomicBool,
}
