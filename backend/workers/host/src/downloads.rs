//! Download requests contain configuration and file descriptors, never file bodies.

use std::num::{NonZeroU32, NonZeroU64};
use std::path::PathBuf;

use axlauncher_download_spi::{DownloadJob, DownloadMode, ExtraDigest, PackOrigins, TransferStats};
use axlauncher_network::{DnsResolution, MirrorSettings, ReqwestNetwork};
use serde::{Deserialize, Serialize};

pub(crate) use super::download_client::DownloadLease;
pub use super::download_client::{Downloads, configure_limits, stats};
pub(crate) use super::download_client::{close, configure, wait_closed};
pub use super::download_progress::{ProgressSnapshot, TransferProgress};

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
    pub fn network(&self, dns: DnsResolution) -> Result<ReqwestNetwork, String> {
        let result = match self {
            Self::Mirrors(settings) => ReqwestNetwork::desktop_with_mirrors(settings.clone(), dns),
            Self::Pack(origins) => {
                let allows: fn(&url::Url) -> bool = match origins {
                    PackOrigins::Modrinth => |url| PackOrigins::Modrinth.allows(url, true),
                    PackOrigins::CurseForge => |url| PackOrigins::CurseForge.allows(url, true),
                    PackOrigins::None => |_| false,
                };
                let range_redirect_host =
                    (*origins == PackOrigins::CurseForge).then_some(PackOrigins::CURSEFORGE_EDGE);
                ReqwestNetwork::desktop_with_download_policy(dns, allows, range_redirect_host)
            }
        };
        result.map_err(|error| error.to_string())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    revision: u64,
    connections: NonZeroU32,
    speed: Option<NonZeroU64>,
}

impl Limits {
    pub(crate) const fn new(
        revision: u64,
        connections: NonZeroU32,
        speed: Option<NonZeroU64>,
    ) -> Self {
        Self {
            revision,
            connections,
            speed,
        }
    }

    pub const fn revision(self) -> u64 {
        self.revision
    }
    pub const fn connections(self) -> NonZeroU32 {
        self.connections
    }
    pub const fn speed(self) -> Option<NonZeroU64> {
        self.speed
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            revision: 0,
            connections: NonZeroU32::new(256).unwrap_or(NonZeroU32::MIN),
            speed: None,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub enum Command {
    Transfer(Box<Transfer>),
    Configure(Limits),
}

#[derive(Serialize, Deserialize)]
pub struct Transfer {
    route: Route,
    dns: DnsResolution,
    file: File,
    progress: bool,
    limits: Limits,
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
    mode: DownloadMode,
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

    pub(crate) fn with_file(route: Route, mut file: File) -> Self {
        if route == Route::Pack(PackOrigins::CurseForge) {
            file.add_curseforge_alternates();
        }
        Self {
            route,
            dns: crate::dns_resolution(),
            file,
            progress: false,
            limits: Limits::default(),
        }
    }

    pub(crate) fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    pub fn limits(&self) -> Limits {
        self.limits
    }

    pub(crate) fn with_progress(mut self, progress: bool) -> Self {
        self.progress = progress;
        self
    }

    pub fn tracks_progress(&self) -> bool {
        self.progress
    }

    pub fn route(&self) -> &Route {
        &self.route
    }

    pub fn dns(&self) -> DnsResolution {
        self.dns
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
            mode: job.mode,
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
            mode: self.mode,
        }
    }

    pub(crate) fn destination(&self) -> &std::path::Path {
        &self.destination
    }

    pub(crate) fn size(&self) -> Option<u64> {
        self.size
    }

    pub fn digest(&self) -> Option<ExtraDigest> {
        self.digest
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Reply {
    Stats(TransferStats),
    Progress(u64),
    NotFound,
    Cancelled,
}

#[cfg(test)]
#[path = "../../../../tests/backend/workers/host/src/downloads.rs"]
mod tests;
