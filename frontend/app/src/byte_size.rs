// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Binary byte counts as the interface displays them.

const UNIT: f64 = 1024.0;
const UNITS: [&str; 3] = ["KiB", "MiB", "GiB"];
const LARGEST: &str = "GiB";

/// A byte count with one decimal in the largest binary unit below it.
pub(crate) fn byte_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / UNIT;
    let mut unit = 0;
    while value >= UNIT && unit + 1 < UNITS.len() {
        value /= UNIT;
        unit += 1;
    }
    let label = UNITS.get(unit).copied().unwrap_or(LARGEST);
    format!("{value:.1} {label}")
}

#[cfg(test)]
#[path = "../../../tests/frontend/app/src/byte_size.rs"]
mod tests;
