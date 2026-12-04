// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop modpack inspection, acquisition and staged profile publication.
//!
mod acquisition;
mod command;
mod facade;
mod finalize;
mod install;
mod suspended;
mod types;

pub use command::ModpackRequest;
pub use facade::{ModpackClient, ModpackInspectReply, ModpackInstallReply};
pub use types::{
    ManualFilePrompt, ModpackCancellation, ModpackGameStage, ModpackGameState, ModpackInspectError,
    ModpackInspectView, ModpackInstallError, ModpackInstallResult, ModpackInstallTerminal,
    ModpackOptionView, ModpackPackState, ModpackProgressEvent, ModpackResume,
    ModpackTerminalOutcome,
};

async fn blocking<T: Send + 'static>(
    run: impl FnOnce() -> T + Send + 'static,
) -> Result<T, axlauncher_scheduler_backend::SchedulerError> {
    tokio::task::spawn_blocking(run)
        .await
        .map_err(|_| axlauncher_scheduler_backend::SchedulerError::Interrupted)
}
