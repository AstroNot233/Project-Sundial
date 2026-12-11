//! Public BBSMC modpack lookups and browser download links.

use std::collections::HashSet;

use axlauncher_network::metadata::{MetadataError, MetadataHttp, MetadataMethod, MetadataResponse};
use axlauncher_spi::modrinth::{
    Comparison, Facet, FacetField, Project, ProjectKey, Search, SearchPage, VersionType,
};
use serde::{Deserialize, de::DeserializeOwned};
use url::Url;

const API_ORIGIN: &str = "https://api.bbsmc.net/";
const MODPACK_NOT_FOUND: &str = "BBSMC modpack not found.";
const USER_AGENT: &str = concat!(
    "Axolotl-Launcher/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/Axolotl-Launcher/Project-Sundial)"
);

/// BBSMC metadata requests belonging to one desktop lookup and its I/O runtime.
pub struct Catalog(MetadataHttp);

impl Catalog {
    pub fn public() -> Result<Self, String> {
        MetadataHttp::desktop(USER_AGENT)
            .map(Self)
            .map_err(lookup_error)
    }

    /// Searches BBSMC's catalog with the modpack facet on every request.
    pub async fn search(&self, mut search: Search) -> Result<SearchPage, String> {
        search.facets.push(vec![Facet {
            field: FacetField::ProjectType,
            comparison: Comparison::Equal,
            value: "modpack".into(),
        }]);
        let url = super::modrinth::v2_search_url(&endpoint(&[])?, search)
            .map_err(|_| "Invalid BBSMC search.".to_owned())?;
        self.get(url, lookup_error).await
    }

    /// Resolves a project ID or slug to a BBSMC modpack.
    pub async fn modpack(&self, key: &ProjectKey) -> Result<Project, String> {
        let url = endpoint(&["v2", "project", key.as_str()])?;
        let project: Project = self.get(url, modpack_lookup_error).await?;
        if project.project_type == "modpack"
            && (project.id == key.as_str() || project.slug.eq_ignore_ascii_case(key.as_str()))
        {
            Ok(project)
        } else {
            Err(MODPACK_NOT_FOUND.into())
        }
    }

    /// Fetches the full version list in the order BBSMC displays it.
    pub async fn versions(&self, project: &ProjectKey) -> Result<Vec<ModpackVersion>, String> {
        let mut url = endpoint(&["v2", "project", project.as_str(), "version"])?;
        // BBSMC can apply its limit before sorting by publication date.
        url.query_pairs_mut()
            .append_pair("include_changelog", "false");
        self.get(url, lookup_error).await
    }

    async fn get<T: DeserializeOwned>(
        &self,
        url: Url,
        map_error: fn(MetadataError) -> String,
    ) -> Result<T, String> {
        let (_, response) = self
            .0
            .send(MetadataMethod::Get, url, "application/json")
            .await
            .map_err(map_error)?;
        let body = match response.map_err(map_error)? {
            MetadataResponse::Body(body) => body,
            MetadataResponse::Redirect { status, .. } => {
                return Err(map_error(MetadataError::Http(status)));
            }
        };
        serde_json::from_slice(&body).map_err(|_| "BBSMC returned an invalid response.".into())
    }
}

/// The site the browser opens for a BBSMC modpack download.
#[derive(Clone)]
pub enum DownloadSite {
    Baidu,
    Quark,
    Xunlei,
    BbsMcCdn(String),
}

/// A validated HTTPS link for downloading the archive in a browser.
#[derive(Clone)]
pub struct ExternalDownload {
    url: Url,
    site: DownloadSite,
}

impl ExternalDownload {
    pub fn url(&self) -> &Url {
        &self.url
    }

    pub fn site(&self) -> &DownloadSite {
        &self.site
    }
}

#[derive(Deserialize)]
pub struct ModpackVersion {
    #[serde(flatten)]
    version: VersionMetadata,
    disk_urls: Option<Vec<DiskUrl>>,
    files: Option<Vec<ArchiveFile>>,
}

/// Release metadata used by Discovery.
#[derive(Deserialize)]
#[non_exhaustive]
pub struct VersionMetadata {
    pub id: String,
    pub project_id: String,
    pub version_number: String,
    pub date_published: String,
    pub version_type: VersionType,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
}

#[derive(Deserialize)]
struct DiskUrl {
    url: String,
}

#[derive(Deserialize)]
struct ArchiveFile {
    filename: Option<String>,
    url: Option<String>,
}

impl ModpackVersion {
    /// Download links preserve the published order within each source and omit duplicates.
    pub fn into_parts(self) -> (VersionMetadata, Vec<ExternalDownload>) {
        let version = self.version;
        let mut seen = HashSet::new();
        let downloads = self
            .disk_urls
            .unwrap_or_default()
            .into_iter()
            .filter_map(|entry| cloud_download(&entry.url))
            .chain(
                self.files
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|file| cdn_download(file, &version)),
            )
            .filter(|entry| seen.insert(entry.url.clone()))
            .collect();
        (version, downloads)
    }
}

fn cdn_download(file: ArchiveFile, version: &VersionMetadata) -> Option<ExternalDownload> {
    let name = file.filename?;
    let (_, extension) = name.rsplit_once('.')?;
    if name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
        || !["mrpack", "zip"]
            .iter()
            .any(|allowed| extension.eq_ignore_ascii_case(allowed))
    {
        return None;
    }
    let url = https_url(file.url.as_deref()?)?;
    let mut segments = url.path_segments()?;
    if url.host_str()? != "cdn.bbsmc.net"
        || !segments.by_ref().take(5).eq([
            "bbsmc",
            "data",
            version.project_id.as_str(),
            "versions",
            version.id.as_str(),
        ])
    {
        return None;
    }
    let (_, suffix) = segments.next()?.rsplit_once('.')?;
    (segments.next().is_none() && extension.eq_ignore_ascii_case(suffix)).then_some(
        ExternalDownload {
            url,
            site: DownloadSite::BbsMcCdn(name),
        },
    )
}

fn https_url(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    Some(url)
}

fn cloud_download(value: &str) -> Option<ExternalDownload> {
    let url = https_url(value)?;
    let site = match url.host_str()? {
        "pan.baidu.com" => DownloadSite::Baidu,
        "pan.quark.cn" => DownloadSite::Quark,
        "pan.xunlei.com" => DownloadSite::Xunlei,
        _ => return None,
    };
    Some(ExternalDownload { url, site })
}

fn endpoint(segments: &[&str]) -> Result<Url, String> {
    let invalid = || "Invalid BBSMC API origin.".to_owned();
    let mut url = Url::parse(API_ORIGIN).map_err(|_| invalid())?;
    url.path_segments_mut()
        .map_err(|()| invalid())?
        .clear()
        .extend(segments);
    Ok(url)
}

fn modpack_lookup_error(error: MetadataError) -> String {
    match error {
        MetadataError::Http(404) => MODPACK_NOT_FOUND.into(),
        _ => lookup_error(error),
    }
}

fn lookup_error(error: MetadataError) -> String {
    match error {
        MetadataError::Http(status) => format!("BBSMC returned HTTP {status}."),
        MetadataError::Timeout => "The BBSMC request timed out.".into(),
        MetadataError::Transport => "Could not reach BBSMC.".into(),
        MetadataError::BodyTooLarge => "The BBSMC response was too large.".into(),
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/content/catalog/src/bbsmc.rs"]
mod tests;
