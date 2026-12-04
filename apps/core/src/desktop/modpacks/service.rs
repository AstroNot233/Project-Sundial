// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop modpack inspection, acquisition and staged profile publication.
//!
//! The frontend chooses an archive, options and manual files. This service
//! owns planning, downloads, digest verification, staging and the committed
//! profile publication. Progress is best effort; the terminal event reserves
//! capacity before any work that can commit a profile.

mod acquisition;
mod handle;
mod install;
mod observation;
mod state;
mod types;

pub use handle::{DesktopModpacks, ModpackInstallHandle};
pub(super) use types::Cancellation;
pub use types::{
    ManualFilePrompt, ModpackGameStage, ModpackGameState, ModpackInspectError, ModpackInspectView,
    ModpackInstallError, ModpackInstallTerminal, ModpackOptionView, ModpackPackState,
    ModpackProgressEvent, ModpackRunError, ModpackTerminalOutcome,
};

#[cfg(test)]
#[path = "../../../../../tests/apps/core/src/desktop/modpacks/service.rs"]
mod tests;
