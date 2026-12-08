// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Identification, update checks and read models for instance content.

#![forbid(unsafe_code)]

mod catalog_summary;
mod curseforge;
mod dependencies;
pub mod file_reads;
mod icons;
mod listing;
mod pack_ownership;
pub use pack_ownership::PackOwnership;
mod modrinth;
pub mod operations;
#[path = "operations/plan.rs"]
pub mod plan;
pub mod ports;
mod project;
mod resolve;
pub mod targets;

use axlauncher_content_index::{ContentIndex, IndexError, IndexSession};

pub use catalog_summary::{ProjectSummary, VersionSummary};
pub use listing::{
    CatalogDetails, ContentEntry, ContentState, UpdateState, enabled_projects, missing_required,
    required_by,
};
pub use project::{ProjectRefresh, refresh_with_ports};
pub use resolve::{ResolveContext, ResolveProgress, identify_archives, resolve};

type ProjectReplacement = (
    axlauncher_content_index::ProjectRecord,
    Vec<axlauncher_content_index::VersionRecord>,
    Vec<axlauncher_content_index::UpdateRecord>,
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteCoverage {
    Modrinth,
    Complete,
    CurseForgeSkipped,
    Offline,
    TimedOut,
    RateLimited { retry_after_seconds: u32 },
    IndexUnavailable,
}

async fn database<T: Send + 'static>(
    index: ContentIndex,
    operation: impl FnOnce(IndexSession<'_>) -> Result<T, IndexError> + Send + 'static,
) -> Result<T, IndexError> {
    tokio::task::spawn_blocking(move || operation(index.session()?))
        .await
        .map_err(std::io::Error::other)?
}
