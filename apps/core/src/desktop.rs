// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop application services and their wiring ports.

use std::future::Future;

pub mod accounts;
pub mod configuration;
pub mod content_catalog;
pub use content_catalog::desktop_service as curseforge;
pub mod events;
pub mod installation;
pub mod instance_settings;
pub mod instances;
pub mod java;
pub mod launching;
pub mod modpacks;
pub use content_catalog::images as project_images;
pub mod settings;

pub use events::bootstrap;
pub use events::content;

pub mod catalog {
    pub use super::launching::{loader_versions, minecraft_versions, supported_loaders};
}

pub mod sources {
    pub use super::settings::{DownloadOptions, fallen_proxy};
}

pub mod downloads {
    use axlauncher_download_spi::PackOrigins;
    use axlauncher_storage::DataDir;

    pub use axlauncher_worker::downloads::{Downloads, Route as DownloadRoute, stats};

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
