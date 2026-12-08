// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io::{self, Read};

use axlauncher_download_spi::ExtraDigest;

/// One pinned client file with alternate sources and required integrity checks.
#[axlauncher_attributes::compat_scope]
#[derive(Clone)]
pub struct Download {
    pub(super) path: String,
    pub(super) urls: Vec<String>,
    pub(super) size_hint: Option<u64>,
    pub(super) sha1: Option<String>,
    pub(super) sha512: Option<[u8; 64]>,
    #[compat(
        reason = "Older CurseForge API file records omit SHA-1 hashes and only publish MD5 digests",
        remove_when = "All supported CurseForge modpack file records provide SHA-1 hashes"
    )]
    pub(super) md5: Option<[u8; 16]>,
    pub(super) manual_url: Option<String>,
    pub(super) origin: Option<(
        axlauncher_domain::content::ProjectRef,
        axlauncher_domain::content::VersionRef,
    )>,
    pub(super) option: Option<String>,
}

impl Download {
    pub fn origin(
        &self,
    ) -> Option<&(
        axlauncher_domain::content::ProjectRef,
        axlauncher_domain::content::VersionRef,
    )> {
        self.origin.as_ref()
    }

    pub fn option(&self) -> Option<&str> {
        self.option.as_deref()
    }
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn urls(&self) -> &[String] {
        &self.urls
    }

    /// The manifest's estimate, used to schedule transfers.
    pub fn size_hint(&self) -> Option<u64> {
        self.size_hint
    }

    pub fn sha1(&self) -> Option<&str> {
        self.sha1.as_deref()
    }

    pub fn extra_digest(&self) -> Option<ExtraDigest> {
        self.sha512
            .map(ExtraDigest::sha512)
            .or_else(|| self.md5.map(ExtraDigest::Md5))
    }

    /// An official page where a user can obtain an unavailable download.
    pub fn manual_url(&self) -> Option<&str> {
        self.manual_url.as_deref()
    }

    /// Extra digests complement the transfer engine's SHA-1 check.
    pub fn verify(&self, input: impl Read) -> io::Result<()> {
        self.extra_digest()
            .map_or(Ok(()), |digest| digest.verify(input))
    }
}
