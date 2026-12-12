//! Desktop entry point for CurseForge catalog lookups and pinned imports.

use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axlauncher_content_catalog::curseforge::Catalog;
use axlauncher_network::DnsResolution;
use axlauncher_network::auth::AuthHttp;
use axlauncher_network_spi::auth::{ApiKey, AuthNetwork, TransportError};
use axlauncher_observability::{Metrics, metric};
use tracing::Instrument;

pub use axlauncher_content_catalog::curseforge::{
    Author, CatalogError, Category, File, FileDependency, FileGameVersion, FileHash, FileIndex,
    FileReleaseType, FingerprintMatches, GameVersionType, GameVersions, Links, Logo, Mod,
    Screenshot, Search, SearchSort, SortOrder,
};
pub use axlauncher_spi::curseforge::{
    FileFilters, ModLoaderType, ModpackCatalog, Page, PageRequest,
};

type CatalogCache = Mutex<Option<Arc<Catalog<AuthHttp>>>>;

// One client per resolution choice, so a settings change applies to the next lookup.
static DOH_CATALOG: CatalogCache = Mutex::new(None);
static SYSTEM_CATALOG: CatalogCache = Mutex::new(None);

pub(crate) fn cached_catalog<N: AuthNetwork>(
    cache: &Mutex<Option<Arc<Catalog<N>>>>,
    key: Result<&ApiKey, CatalogError>,
    transport: impl FnOnce() -> Result<N, TransportError>,
) -> Result<Arc<Catalog<N>>, CatalogError> {
    let key = key?;
    let mut cache = cache.lock().expect("CurseForge catalog cache");
    if let Some(catalog) = cache.as_ref() {
        return Ok(Arc::clone(catalog));
    }
    let transport = transport().map_err(|_| CatalogError::Transport)?;
    let catalog = Arc::new(Catalog::new(transport, key.clone()));
    *cache = Some(Arc::clone(&catalog));
    Ok(catalog)
}

fn catalog() -> Result<Arc<Catalog<AuthHttp>>, CatalogError> {
    let dns = axlauncher_worker::dns_resolution();
    let cache = match dns {
        DnsResolution::Doh => &DOH_CATALOG,
        DnsResolution::System => &SYSTEM_CATALOG,
    };
    cached_catalog(cache, crate::secrets::curseforge(), || {
        AuthHttp::desktop(dns)
    })
}

/// A catalog capability; it does not own or return the launcher secret.
pub struct DesktopCurseForge;

impl DesktopCurseForge {
    pub fn is_configured(&self) -> bool {
        crate::secrets::curseforge().is_ok()
    }

    pub(super) fn is_missing_key(&self) -> bool {
        matches!(
            crate::secrets::curseforge(),
            Err(CatalogError::MissingApiKey)
        )
    }

    pub async fn search(&self, search: Search) -> Result<Page<Mod>, CatalogError> {
        observed("search", async { catalog()?.search(search).await }).await
    }

    pub async fn get_mod(&self, mod_id: u32) -> Result<Mod, CatalogError> {
        observed("get_mod", async { catalog()?.get_mod(mod_id).await }).await
    }

    /// Resolves a unique CurseForge project, optionally within a Minecraft content class.
    pub async fn get_mod_by_slug(
        &self,
        slug: &str,
        class_id: Option<u32>,
    ) -> Result<Mod, CatalogError> {
        catalog()?.get_mod_by_slug(slug, class_id).await
    }

    /// Looks up projects by ID in bounded batches.
    pub async fn get_mods(&self, ids: &[u32]) -> Result<Vec<Mod>, CatalogError> {
        observed("get_mods", async { catalog()?.get_mods(ids).await }).await
    }

    pub async fn list_files(
        &self,
        mod_id: u32,
        page: PageRequest,
    ) -> Result<Page<File>, CatalogError> {
        observed("list_files", async {
            catalog()?.list_files(mod_id, page).await
        })
        .await
    }

    /// File listings can be filtered to the instance's game version and loader.
    pub async fn list_files_filtered(
        &self,
        mod_id: u32,
        page: PageRequest,
        filters: &FileFilters,
    ) -> Result<Page<File>, CatalogError> {
        catalog()?.list_files_filtered(mod_id, page, filters).await
    }

    pub async fn get_file(&self, mod_id: u32, file_id: u32) -> Result<File, CatalogError> {
        observed("get_file", async {
            catalog()?.get_file(mod_id, file_id).await
        })
        .await
    }

    /// Looks up files by ID in bounded batches.
    pub async fn get_files(&self, ids: &[u32]) -> Result<Vec<File>, CatalogError> {
        observed("get_files", async { catalog()?.get_files(ids).await }).await
    }

    /// Queries precomputed CurseForge fingerprints against Minecraft files in bounded batches.
    pub async fn match_fingerprints(
        &self,
        fingerprints: &[u32],
    ) -> Result<FingerprintMatches, CatalogError> {
        if fingerprints.is_empty() {
            return Ok(FingerprintMatches::new());
        }
        catalog()?.match_fingerprints(fingerprints).await
    }

    pub async fn download_url(
        &self,
        mod_id: u32,
        file_id: u32,
    ) -> Result<Option<url::Url>, CatalogError> {
        observed("download_url", async {
            catalog()?.download_url(mod_id, file_id).await
        })
        .await
    }

    /// Project descriptions are untrusted provider HTML.
    pub async fn description(&self, mod_id: u32) -> Result<String, CatalogError> {
        observed("description", async {
            catalog()?.description(mod_id).await
        })
        .await
    }

    /// File changelogs are untrusted provider HTML.
    pub async fn changelog(&self, mod_id: u32, file_id: u32) -> Result<String, CatalogError> {
        observed("changelog", async {
            catalog()?.changelog(mod_id, file_id).await
        })
        .await
    }

    pub async fn categories(&self, class_id: Option<u32>) -> Result<Vec<Category>, CatalogError> {
        observed("categories", async {
            catalog()?.categories(class_id).await
        })
        .await
    }

    /// Minecraft version groups and their published version strings.
    pub async fn game_versions(&self) -> Result<Vec<GameVersions>, CatalogError> {
        catalog()?.game_versions().await
    }

    /// Metadata for the version type IDs accepted by search and file filters.
    pub async fn game_version_types(&self) -> Result<Vec<GameVersionType>, CatalogError> {
        catalog()?.game_version_types().await
    }
}

impl ModpackCatalog for DesktopCurseForge {
    async fn get_mods(&self, ids: &[u32]) -> Result<Vec<Mod>, CatalogError> {
        DesktopCurseForge::get_mods(self, ids).await
    }

    async fn get_files(&self, ids: &[u32]) -> Result<Vec<File>, CatalogError> {
        DesktopCurseForge::get_files(self, ids).await
    }
}

async fn observed<T>(
    operation: &'static str,
    request: impl Future<Output = Result<T, CatalogError>>,
) -> Result<T, CatalogError> {
    let started = Instant::now();
    let metrics = Metrics::global();
    metrics.counter(metric::NETWORK_REQUESTS).inc();
    let span = tracing::info_span!("curseforge.request", operation = operation);
    let result = request.instrument(span).await;
    metrics
        .histogram(metric::NETWORK_DURATION)
        .observe(started.elapsed());
    if result.is_err() {
        metrics.counter(metric::NETWORK_FAILURES).inc();
    }
    result
}
