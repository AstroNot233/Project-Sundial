// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{ContentIndex, Lookup, Platform, VersionRecord};
use axlauncher_instance_content::operations::DownloadSource;
use axlauncher_storage::DataDir;

pub(super) fn seed_installed(
    data: &DataDir,
    downloads: impl IntoIterator<Item = (VersionRecord, DownloadSource)>,
) {
    let mut versions = Vec::new();
    let mut lookups = Vec::new();
    let mut fingerprints = Vec::new();
    for (record, source) in downloads {
        if let (Some(sha1), Some(platform)) = (source.verified_sha1(), record.reference.platform())
        {
            fingerprints.extend(
                source
                    .fingerprint
                    .filter(|_| platform == Platform::CurseForge)
                    .map(|fingerprint| (sha1.clone(), fingerprint)),
            );
            lookups.push(Lookup {
                sha1,
                platform,
                version: Some(record.reference.clone()),
            });
        }
        versions.push(record);
    }
    if versions.is_empty() {
        return;
    }
    if let Err(error) = ContentIndex::new(data).session().and_then(|session| {
        session.store(&versions, &[], &lookups, &[])?;
        if !fingerprints.is_empty() {
            session.store_fingerprints(&fingerprints)?;
        }
        Ok(())
    }) {
        tracing::debug!(%error, "could not cache verified mod downloads");
    }
}
