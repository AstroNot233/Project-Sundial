// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop modpack inspection, acquisition and staged profile publication.
//!
mod acquisition;
mod archive;
mod catalog;
mod command;
mod facade;
mod finalize;
mod identify;
mod install;
mod lock;
mod options;
mod progress;
mod request;
mod suspended;
mod types;
mod updates;
mod upgrade;

pub use axlauncher_domain::pack::PackLink;
pub use catalog::CatalogPack;
pub use facade::{ModpackClient, ModpackInspectReply, ModpackInstallReply};
pub use progress::{ModpackGameStage, ModpackGameState, ModpackPackState, ModpackProgressEvent};
pub use request::ModpackRequest;
pub use types::{
    ManualFilePrompt, ModpackCancellation, ModpackInspectError, ModpackInspectView,
    ModpackInstallError, ModpackInstallResult, ModpackInstallTerminal, ModpackOptionView,
    ModpackResume, ModpackTerminalOutcome,
};
pub use updates::PackUpdate;
pub use upgrade::{
    PackGameChange, PackReviewGroup, PackReviewRow, PackUpgradeReview, ReviewDecision,
};

async fn blocking<T: Send + 'static>(
    run: impl FnOnce() -> T + Send + 'static,
) -> Result<T, axlauncher_scheduler_backend::SchedulerError> {
    tokio::task::spawn_blocking(run)
        .await
        .map_err(|_| axlauncher_scheduler_backend::SchedulerError::Interrupted)
}
