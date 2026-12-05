// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use sysinfo::{MemoryRefreshKind, RefreshKind, System};

/// A snapshot of the host's physical memory, including reclaimable memory.
pub struct PhysicalMemory {
    available_bytes: u64,
    total_bytes: u64,
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/storage/src/memory.rs"]
mod tests;

impl PhysicalMemory {
    const UNAVAILABLE: Self = Self {
        available_bytes: 0,
        total_bytes: 0,
    };

    /// Refreshes RAM figures without collecting CPU or process information.
    ///
    /// A zero total signals an unavailable or inconsistent reading; callers
    /// can choose a conservative budget instead of assuming a host capacity.
    pub fn read() -> Self {
        let refresh = RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram());
        Self::from_system(System::new_with_specifics(refresh))
    }

    fn from_system(system: Result<System, sysinfo::Error>) -> Self {
        let Ok(system) = system else {
            return Self::UNAVAILABLE;
        };
        Self::from_reading(system.available_memory(), system.total_memory())
    }

    fn from_reading(available_bytes: u64, total_bytes: u64) -> Self {
        if total_bytes == 0 || available_bytes > total_bytes {
            return Self::UNAVAILABLE;
        }
        Self {
            available_bytes,
            total_bytes,
        }
    }

    /// Available RAM, including reclaimable memory.
    ///
    /// A zero value may indicate memory pressure; [`Self::total_bytes`] is
    /// also zero if the reading itself is unavailable.
    pub fn available_bytes(&self) -> u64 {
        self.available_bytes
    }

    /// Host capacity in bytes. Zero indicates an unavailable reading.
    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }
}
