// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::PhysicalMemory;

#[test]
fn physical_memory_probe_reports_sane_host_capacity() {
    let memory = PhysicalMemory::read();
    assert!(memory.total_bytes() > 0);
    assert!(memory.available_bytes() <= memory.total_bytes());
}

#[test]
fn unavailable_memory_probe_reports_unknown_capacity() {
    let memory = PhysicalMemory::from_system(Err(sysinfo::Error::Unsupported));
    assert_eq!(memory.total_bytes(), 0);
    assert_eq!(memory.available_bytes(), 0);
}

#[test]
fn inconsistent_memory_readings_are_not_used_for_heap_sizing() {
    for (available, total) in [(0, 0), (2, 1)] {
        let memory = PhysicalMemory::from_reading(available, total);
        assert_eq!(memory.total_bytes(), 0);
        assert_eq!(memory.available_bytes(), 0);
    }
}

#[test]
fn no_available_ram_does_not_discard_a_known_capacity() {
    let total = 8 * 1024 * 1024 * 1024;
    let memory = PhysicalMemory::from_reading(0, total);
    assert_eq!(memory.total_bytes(), total);
    assert_eq!(memory.available_bytes(), 0);
}
