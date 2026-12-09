//! Public BBSMC modpack lookups and cloud download links.

use std::collections::HashSet;

use axlauncher_network::metadata::{MetadataError, MetadataHttp, MetadataMethod, MetadataResponse};
use axlauncher_spi::modrinth::{
    Comparison, Facet, FacetField, Project, ProjectKey, Search, SearchPage, VersionType,
};
use serde::{Deserialize, de::DeserializeOwned};
use url::Url;

const API_ORIGIN: &str = "https://api.bbsmc.net/";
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
        self.get(url).await
    }

    /// Resolves a project ID or slug to a BBSMC modpack.
    pub async fn modpack(&self, key: &ProjectKey) -> Result<Project, String> {
        let url = endpoint(&["v2", "project", key.as_str()])?;
        let project: Project = self.get(url).await?;
        if project.project_type == "modpack"
            && (project.id == key.as_str() || project.slug.eq_ignore_ascii_case(key.as_str()))
        {
            Ok(project)
        } else {
            Err("BBSMC modpack not found.".into())
        }
    }

    /// Fetches the full version list in the order BBSMC displays it.
    pub async fn versions(&self, project: &ProjectKey) -> Result<Vec<ModpackVersion>, String> {
        let mut url = endpoint(&["v2", "project", project.as_str(), "version"])?;
        // BBSMC can apply its limit before sorting by publication date.
        url.query_pairs_mut()
            .append_pair("include_changelog", "false");
        self.get(url).await
    }

    async fn get<T: DeserializeOwned>(&self, url: Url) -> Result<T, String> {
        let (_, response) = self
            .0
            .send(MetadataMethod::Get, url, "application/json")
            .await
            .map_err(lookup_error)?;
        let body = match response.map_err(lookup_error)? {
            MetadataResponse::Body(body) => body,
            MetadataResponse::Redirect { status, .. } => {
                return Err(lookup_error(MetadataError::Http(status)));
            }
        };
        serde_json::from_slice(&body).map_err(|_| "BBSMC returned an invalid response.".into())
    }
}

/// Known cloud drives linked from BBSMC modpack versions.
#[derive(Clone, Copy)]
pub enum CloudDrive {
    Baidu,
    Quark,
    Xunlei,
}

/// A validated HTTPS share URL and the cloud drive that owns it.
#[derive(Clone)]
pub struct CloudDownload {
    url: Url,
    drive: CloudDrive,
}

impl CloudDownload {
    pub fn url(&self) -> &Url {
        &self.url
    }

    pub fn drive(&self) -> CloudDrive {
        self.drive
    }
}

#[derive(Deserialize)]
pub struct ModpackVersion {
    #[serde(flatten)]
    version: VersionMetadata,
    disk_urls: Option<Vec<DiskUrl>>,
}

/// Release metadata used by Discovery. BBSMC file records are ignored on decode.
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

impl ModpackVersion {
    /// Cloud shares are deduplicated and kept in the order provided by BBSMC.
    pub fn into_parts(self) -> (VersionMetadata, Vec<CloudDownload>) {
        let mut seen = HashSet::new();
        let downloads = self
            .disk_urls
            .unwrap_or_default()
            .into_iter()
            .filter_map(|entry| cloud_download(&entry.url))
            .filter(|entry| seen.insert(entry.url.clone()))
            .collect();
        (self.version, downloads)
    }
}

fn cloud_download(value: &str) -> Option<CloudDownload> {
    let url = Url::parse(value).ok()?;
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let drive = match url.host_str()? {
        "pan.baidu.com" => CloudDrive::Baidu,
        "pan.quark.cn" => CloudDrive::Quark,
        "pan.xunlei.com" => CloudDrive::Xunlei,
        _ => return None,
    };
    Some(CloudDownload { url, drive })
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

fn lookup_error(error: MetadataError) -> String {
    match error {
        MetadataError::Http(404) => "BBSMC modpack not found.".into(),
        MetadataError::Http(status) => format!("BBSMC returned HTTP {status}."),
        MetadataError::Timeout => "The BBSMC request timed out.".into(),
        MetadataError::Transport => "Could not reach BBSMC.".into(),
        MetadataError::BodyTooLarge => "The BBSMC response was too large.".into(),
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/content/catalog/src/bbsmc.rs"]
mod tests;
