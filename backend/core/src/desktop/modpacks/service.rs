// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop modpack inspection, acquisition and staged profile publication.
//!
mod acquisition;
mod archive;
use archive::catalog;
mod command;
mod export;
mod facade;
mod finalize;
mod identify;
mod install;
use acquisition::lock;
mod options;
mod request;
mod suspended;
mod types;
mod updates;
mod upgrade;

pub use axlauncher_domain::pack::PackLink;
pub use catalog::CatalogPack;
pub use catalog::PackUpdate;
pub use export::{
    ExportCandidate, ExportCategory, ExportGroup, ExportSources, ModpackExportCancellation,
    ModpackExportError, ModpackExportFormat, ModpackExportMetadata, ModpackExportProgressEvent,
    ModpackExportReply, ModpackExportRequest, ModpackExportResult, ModpackExportSnapshot,
    ModpackExportSnapshotReply, ModpackExportStage, default_export_directory,
};
pub use facade::{ModpackClient, ModpackInspectReply, ModpackInstallReply};
pub use request::ModpackRequest;
pub use types::progress::{
    ModpackGameStage, ModpackGameState, ModpackPackState, ModpackProgressEvent,
};
pub use types::review::{
    PackGameChange, PackReviewGroup, PackReviewRow, PackUpgradeReview, ReviewDecision,
};
pub use types::{
    ManualFilePrompt, ModpackCancellation, ModpackInspectError, ModpackInspectView,
    ModpackInstallError, ModpackInstallResult, ModpackInstallTerminal, ModpackOptionView,
    ModpackResume, ModpackTerminalOutcome,
};

async fn blocking<T: Send + 'static>(
    run: impl FnOnce() -> T + Send + 'static,
) -> Result<T, axlauncher_scheduler_backend::SchedulerError> {
    tokio::task::spawn_blocking(run)
        .await
        .map_err(|_| axlauncher_scheduler_backend::SchedulerError::Interrupted)
}
