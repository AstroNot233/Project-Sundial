// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Seed map history persists through the State owner's document API.

use super::data::DataRoot;
pub use axlauncher_state::seed_map::{
    Completed, HISTORY_LIMIT, SavedMarker, SeedEntry, SeedHistory, SeedHistoryError, SeedSource,
};

/// Blocking read; call from a background task.
pub fn load(root: &DataRoot) -> Result<SeedHistory, SeedHistoryError> {
    axlauncher_state::seed_map::load(&root.0)
}

/// Blocking locked edit; returns the published history.
pub fn update(
    root: &DataRoot,
    edit: impl FnOnce(&mut SeedHistory),
) -> Result<SeedHistory, SeedHistoryError> {
    axlauncher_state::seed_map::update(&root.0, edit).map(|((), history)| history)
}
