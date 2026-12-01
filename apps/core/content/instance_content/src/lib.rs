// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Identification, update checks and read models for instance content.

#![forbid(unsafe_code)]

mod batches;
mod curseforge;
mod dependencies;
pub mod file_reads;
mod icons;
mod listing;
mod modrinth;
pub mod operations;
pub mod ports;
mod project;
pub mod targets;

pub use listing::{
    CatalogDetails, ContentEntry, ContentState, ProjectSummary, UpdateState, VersionSummary,
    missing_required, required_by,
};
pub use modrinth::{ResolveContext, resolve};
pub use project::refresh_with_ports;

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
    RateLimited { retry_after_seconds: u32 },
    IndexUnavailable,
}
