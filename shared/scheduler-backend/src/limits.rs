// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroUsize;

/// Admission limits for one backend role instance.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    active_scopes: NonZeroUsize,
    queued_per_scope: NonZeroUsize,
    deduplication_window: NonZeroUsize,
}

impl Limits {
    pub const fn new(
        active_scopes: NonZeroUsize,
        queued_per_scope: NonZeroUsize,
        deduplication_window: NonZeroUsize,
    ) -> Self {
        Self {
            active_scopes,
            queued_per_scope,
            deduplication_window,
        }
    }

    pub const fn active_scopes(self) -> usize {
        self.active_scopes.get()
    }

    pub const fn queued_per_scope(self) -> usize {
        self.queued_per_scope.get()
    }

    pub const fn deduplication_window(self) -> usize {
        self.deduplication_window.get()
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            active_scopes: NonZeroUsize::new(32).unwrap_or(NonZeroUsize::MIN),
            queued_per_scope: NonZeroUsize::new(16).unwrap_or(NonZeroUsize::MIN),
            deduplication_window: NonZeroUsize::new(4_096).unwrap_or(NonZeroUsize::MIN),
        }
    }
}
