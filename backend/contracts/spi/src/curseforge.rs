//! CurseForge metadata shared by the public catalog and modpack planner.

use serde::Deserialize;

mod files;
pub use files::{FileFilters, ModLoaderType, Page, PageRequest, validate_game_version};

pub const MINECRAFT_GAME_ID: u32 = 432;

/// Resolves pinned manifest entries without giving the importer credentials or HTTP access.
pub trait ModpackCatalog: Sync {
    fn get_mods(&self, ids: &[u32]) -> impl Future<Output = Result<Vec<Mod>, CatalogError>> + Send;
    fn get_files(
        &self,
        ids: &[u32],
    ) -> impl Future<Output = Result<Vec<File>, CatalogError>> + Send;
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mod {
    pub id: u32,
    pub game_id: u32,
    pub name: String,
    pub slug: String,
    pub summary: String,
    pub class_id: Option<u32>,
    pub allow_mod_distribution: Option<bool>,
    pub links: Links,
    #[serde(default)]
    pub authors: Vec<Author>,
    pub logo: Option<Logo>,
    pub download_count: Option<u64>,
    pub is_featured: Option<bool>,
    pub date_created: Option<String>,
    pub date_modified: Option<String>,
    pub date_released: Option<String>,
    pub primary_category_id: Option<u32>,
    pub main_file_id: Option<u32>,
    #[serde(default)]
    pub latest_files: Vec<File>,
    #[serde(default)]
    pub latest_files_indexes: Vec<FileIndex>,
    #[serde(default)]
    pub categories: Vec<Category>,
    #[serde(default)]
    pub screenshots: Vec<Screenshot>,
}

/// A file indexed under a game version, release channel and optional loader.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileIndex {
    pub game_version: String,
    pub file_id: u32,
    pub release_type: FileReleaseType,
    pub mod_loader: Option<u8>,
}

#[derive(Debug, Deserialize)]
pub struct Author {
    pub id: u32,
    pub name: String,
    pub url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Logo {
    pub thumbnail_url: Option<String>,
    pub url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Links {
    pub website_url: Option<String>,
    pub wiki_url: Option<String>,
    pub issues_url: Option<String>,
    pub source_url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: u32,
    pub game_id: u32,
    pub name: String,
    pub slug: String,
    pub class_id: Option<u32>,
    pub parent_category_id: Option<u32>,
    pub is_class: Option<bool>,
    pub icon_url: Option<String>,
    pub url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Screenshot {
    pub id: u32,
    pub title: Option<String>,
    pub description: Option<String>,
    pub thumbnail_url: Option<String>,
    pub url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct File {
    pub id: u32,
    pub mod_id: u32,
    pub game_id: u32,
    pub display_name: String,
    pub file_name: String,
    pub file_length: u64,
    pub download_url: Option<String>,
    pub is_available: bool,
    pub game_versions: Vec<String>,
    pub file_date: Option<String>,
    pub file_fingerprint: Option<u32>,
    pub release_type: Option<FileReleaseType>,
    pub download_count: Option<u64>,
    pub is_server_pack: Option<bool>,
    pub server_pack_file_id: Option<u32>,
    #[serde(default)]
    pub sortable_game_versions: Vec<FileGameVersion>,
    #[serde(default)]
    pub dependencies: Vec<FileDependency>,
    #[serde(default)]
    pub hashes: Vec<FileHash>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileGameVersion {
    pub game_version_name: String,
    pub game_version_type_id: Option<u32>,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Deserialize)]
#[serde(from = "u8")]
pub enum FileReleaseType {
    Release,
    Beta,
    Alpha,
    Unknown(u8),
}

impl From<u8> for FileReleaseType {
    fn from(value: u8) -> Self {
        match value {
            1 => Self::Release,
            2 => Self::Beta,
            3 => Self::Alpha,
            other => Self::Unknown(other),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDependency {
    pub mod_id: u32,
    pub relation_type: u8,
}

#[derive(Debug, Deserialize)]
pub struct FileHash {
    pub algo: u32,
    pub value: String,
}

impl FileHash {
    // Values from the CurseForge HashAlgo enum.
    pub const SHA1: u32 = 1;
    pub const MD5: u32 = 2;
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, thiserror::Error)]
pub enum CatalogError {
    #[error(
        "CurseForge is disabled because no API key is configured. Set CURSEFORGE_API_KEY before starting the launcher."
    )]
    MissingApiKey,
    #[error("The configured CurseForge API key is invalid.")]
    InvalidApiKey,
    #[error("Invalid CurseForge catalog request.")]
    InvalidRequest,
    #[error("CurseForge denied access (HTTP {status}).")]
    AccessDenied { status: u16 },
    #[error("CurseForge did not find the requested resource.")]
    NotFound,
    #[error(
        "More than one CurseForge project uses this slug. Select a content type or enter a project ID."
    )]
    AmbiguousSlug,
    #[error("CurseForge rate limit reached; retry in {retry_after_seconds} seconds.")]
    RateLimited { retry_after_seconds: u32 },
    #[error("CurseForge returned HTTP {status}.")]
    Http { status: u16 },
    #[error("The CurseForge request timed out.")]
    Timeout,
    #[error("Could not reach CurseForge.")]
    Transport,
    #[error("CurseForge returned an invalid or oversized response.")]
    InvalidResponse,
    #[error("The CurseForge fingerprint index is not ready.")]
    FingerprintIndexUnavailable,
}

#[cfg(test)]
#[path = "../../../../tests/backend/contracts/spi/src/curseforge.rs"]
mod tests;
