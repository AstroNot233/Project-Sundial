// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const DAY: i64 = 86_400;

/// The Unix time in seconds used for metadata expiry and collection.
pub trait Clock: Send + Sync {
    fn now(&self) -> i64;
}

pub(crate) struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64
    }
}

pub(crate) fn expiry(now: i64, ttl: i64, random: &mut fastrand::Rng) -> i64 {
    now.saturating_add(ttl - random.i64(0..=ttl / 10))
}
