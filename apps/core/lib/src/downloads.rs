//! Download requests contain configuration and file descriptors, never file bodies.

use std::path::PathBuf;

use axlauncher_download_spi::{DownloadJob, ExtraDigest, PackOrigins, TransferStats};
use axlauncher_network::{MirrorSettings, ReqwestNetwork};
use serde::{Deserialize, Serialize};

mod client;
pub use client::{Downloads, stats};
pub(crate) use client::{close, configure, wait_closed};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Route {
    Mirrors(MirrorSettings),
    Pack(PackOrigins),
}

impl Default for Route {
    fn default() -> Self {
        Self::Mirrors(MirrorSettings::default())
    }
}

impl Route {
    pub fn network(&self) -> Result<ReqwestNetwork, String> {
        let result = match self {
            Self::Mirrors(settings) => ReqwestNetwork::desktop_with_mirrors(settings.clone()),
            Self::Pack(origins) => {
                let allows: fn(&url::Url) -> bool = match origins {
                    PackOrigins::Modrinth => |url| PackOrigins::Modrinth.allows(url, true),
                    PackOrigins::CurseForge => |url| PackOrigins::CurseForge.allows(url, true),
                    PackOrigins::None => |_| false,
                };
                let range_redirect_host =
                    (*origins == PackOrigins::CurseForge).then_some(PackOrigins::CURSEFORGE_EDGE);
                ReqwestNetwork::desktop_with_download_policy(allows, range_redirect_host)
            }
        };
        result.map_err(|error| error.to_string())
    }
}

#[derive(Serialize, Deserialize)]
pub struct Transfer {
    route: Route,
    file: File,
}

/// A download job descriptor without transport configuration or credentials.
#[derive(Serialize, Deserialize)]
pub struct File {
    sources: Vec<String>,
    #[serde(with = "crate::path")]
    destination: PathBuf,
    sha1: Option<String>,
    sha1_alternatives: Vec<String>,
    size: Option<u64>,
    batch: bool,
    digest: Option<ExtraDigest>,
}

impl Transfer {
    pub fn new(
        route: Route,
        job: DownloadJob<'_>,
        digest: Option<ExtraDigest>,
    ) -> std::io::Result<Self> {
        Ok(Self::with_file(route, File::new(job, digest)?))
    }

    pub(super) fn with_file(route: Route, mut file: File) -> Self {
        if route == Route::Pack(PackOrigins::CurseForge) {
            file.add_curseforge_alternates();
        }
        Self { route, file }
    }

    pub fn route(&self) -> &Route {
        &self.route
    }

    pub fn file(&self) -> &File {
        &self.file
    }
}

impl File {
    pub fn new(job: DownloadJob<'_>, digest: Option<ExtraDigest>) -> std::io::Result<Self> {
        Ok(Self {
            sources: job
                .sources
                .iter()
                .map(|source| (*source).to_owned())
                .collect(),
            destination: std::path::absolute(job.destination)?,
            sha1: job.sha1.map(str::to_owned),
            sha1_alternatives: job.sha1_alternatives.to_vec(),
            size: job.size,
            batch: job.batch,
            digest,
        })
    }

    fn add_curseforge_alternates(&mut self) {
        let alternates: Vec<_> = self
            .sources
            .iter()
            .filter_map(|source| url::Url::parse(source).ok())
            .flat_map(PackOrigins::curseforge_alternates)
            .map(String::from)
            .collect();
        for url in alternates {
            let missing = !self.sources.contains(&url);
            self.sources.extend(missing.then_some(url));
        }
    }

    pub fn sources(&self) -> Vec<&str> {
        self.sources.iter().map(String::as_str).collect()
    }

    pub fn job<'a>(&'a self, sources: &'a [&'a str]) -> DownloadJob<'a> {
        DownloadJob {
            sources,
            destination: &self.destination,
            sha1: self.sha1.as_deref(),
            sha1_alternatives: &self.sha1_alternatives,
            size: self.size,
            batch: self.batch,
        }
    }

    pub fn digest(&self) -> Option<ExtraDigest> {
        self.digest
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Reply {
    Stats(TransferStats),
    NotFound,
}

#[cfg(test)]
#[path = "../../../../tests/apps/core/lib/src/downloads.rs"]
mod tests;
