// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop application services and their wiring ports.

use std::future::Future;
use std::num::NonZeroU16;

pub mod accounts;
#[path = "bootstrap.rs"]
pub mod bootstrap;
pub mod content_catalog;
#[path = "desktop_data.rs"]
pub mod data;
#[path = "desktop_discovery.rs"]
pub mod discovery;
#[path = "desktop/instance_settings/directory.rs"]
pub mod instance_queries;
pub use content_catalog::desktop_service as curseforge;
pub mod events;
#[path = "desktop/installation/service.rs"]
pub mod installation;
#[path = "desktop/instance_model/model.rs"]
pub mod instance_model;
#[path = "desktop/instance_settings/tree_commands.rs"]
mod instance_pipeline;
#[path = "desktop/instance_settings/selection.rs"]
mod instance_selection;
pub mod instance_settings;
pub mod instances;
pub mod java;
pub mod launching;
#[path = "desktop/modpacks/service.rs"]
pub mod modpacks;
pub use content_catalog::images as project_images;
pub mod settings;

pub use events::content;

const EVENT_SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN.saturating_add(1);

pub mod downloads {
    use axlauncher_download_spi::PackOrigins;
    use axlauncher_storage::DataDir;

    pub use axlauncher_worker::downloads::{Downloads, Route as DownloadRoute, stats};

    pub fn debug_directory(data: &super::data::DataRoot) -> DataDir {
        data.0.clone()
    }

    /// Pack transfers share the download worker and use the provider's approved origins.
    pub fn for_pack(data: DataDir, origins: PackOrigins) -> Downloads {
        Downloads::new(data, DownloadRoute::Pack(origins))
    }
}

pub mod modrinth {
    pub use axlauncher_spi::modrinth::{
        AllProjects, Amount, AnalyticsEvent, Batch, BulkUpdate, CatalogError, Category, Collection,
        CollectionId, Comparison, ContentPlan, ContentRequest, ContentType, CountryCode,
        Dependencies, DependencyType, DerivativeSource, Disclosure, Disclosures, DonationPlatform,
        Facet, FacetField, ForgeLoader, ForgeUpdates, GameVersion, GameVersionFilter,
        GameVersionType, HashAlgorithm, HashBatch, HashLookup, IndividualUpdate, IndividualUpdates,
        License, LicenseId, LicenseText, LinkPlatform, Loader, LoaderFieldQuery, LoaderValue,
        MavenCoordinate, MavenMetadata, MavenPom, MavenResult, MavenVersioning, MavenVersions,
        Member, ModernHit, ModernProject, ModernSearchPage, Organization, PaymentInterval,
        PaymentMethod, PlatformRevenue, Project, ProjectCheck, ProjectGalleryImage, ProjectHit,
        ProjectKey, ProjectLicense, ProjectVersions, Redirect, ResolutionPreferences,
        ResolvedContent, RevenuePoint, RevenueRange, Search, SearchMethod, SearchPage,
        SearchResult, SearchSort, SkippedContent, SkippedReason, Statistics, TeamId, UpdateFilters,
        User, UserHit, UserKey, Version, VersionDependency, VersionFile, VersionFilters,
        VersionHashes, VersionId, VersionKey, VersionSearch, VersionType,
    };
    pub use axlauncher_worker::modrinth::{DesktopModrinth, ModrinthLease};
}

/// A desktop worker runs one operation with its own Tokio I/O driver.
fn on_worker<T>(operation: impl Future<Output = T>) -> std::io::Result<T> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    Ok(runtime.block_on(operation))
}
