// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;

use axlauncher_content_index::{
    Cache, ContentIndex, ContentPath, Freshen, HashedFile, InstalledMatch, ScanFile, hash_file,
    unix_nanos,
};
use axlauncher_instance_content::file_reads::Inventory;
use axlauncher_instance_content::{RemoteCoverage, ResolveContext, file_reads::LocalHash, resolve};
use axlauncher_state::profile::{ContentDestination, scan_destination};
use axlauncher_storage::DataDir;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::super::super::adapters::{ModrinthPort, ProjectImages};
use super::ContentError;
use crate::desktop::curseforge::DesktopCurseForge;

pub(super) async fn identify(
    data: &DataDir,
    modern: Option<&ModrinthPort<'_>>,
    hashes: Vec<LocalHash>,
) -> Result<(), ContentError> {
    let catalog = modern.ok_or_else(|| {
        ContentError::Plan("could not identify installed content through Modrinth".into())
    })?;
    let (send, receive) = mpsc::unbounded_channel();
    for hash in hashes {
        send.send(hash).map_err(|_| ContentError::Runtime)?;
    }
    drop(send);
    let (progress, _updates) = mpsc::unbounded_channel();
    let forge = DesktopCurseForge
        .is_configured()
        .then_some(&DesktopCurseForge);
    let coverage = resolve(
        ContentIndex::new(data),
        receive,
        ResolveContext {
            catalog,
            forge,
            icons: &ProjectImages,
            progress: &progress,
            mode: Freshen::Expired,
            target: None,
            stop: &CancellationToken::new(),
            include_icons: false,
        },
    )
    .await;
    match coverage {
        RemoteCoverage::Complete | RemoteCoverage::Modrinth => Ok(()),
        other => Err(ContentError::Plan(format!(
            "could not identify installed content: {other:?}"
        ))),
    }
}

pub(super) fn unidentified_files(
    inventory: &[(ContentPath, HashedFile, bool)],
    matches: &[Option<InstalledMatch>],
    directory: &Path,
    destination: &ContentDestination,
) -> Vec<LocalHash> {
    let missing: Vec<_> = inventory
        .iter()
        .zip(matches)
        .filter_map(|(file, matched)| matched.is_none().then_some(file))
        .collect();
    let scans = missing.iter().map(|(path, file, enabled)| {
        let scan = ScanFile::new(
            path.clone(),
            file.size,
            file.modified.and_then(unix_nanos),
            None,
        );
        (scan, destination.kind(), *enabled)
    });
    let (mut hashes_to_identify, _) = Inventory::from_scan(&Cache::default(), scans);
    missing
        .into_iter()
        .map(|(path, file, _)| {
            hashes_to_identify.record_hash(
                directory,
                path,
                HashedFile {
                    sha1: file.sha1.clone(),
                    size: file.size,
                    modified: file.modified,
                    filtered_length: file.filtered_length,
                },
            )
        })
        .collect()
}

pub(super) fn scan(
    directory: &Path,
    destination: &ContentDestination,
) -> Result<Vec<(ContentPath, HashedFile, bool)>, ContentError> {
    scan_destination(directory, destination)
        .map_err(|error| ContentError::Plan(error.to_string()))?
        .into_iter()
        .filter_map(|file| Some((ContentPath::new(file.relative_path).ok()?, file.enabled?)))
        .map(|(path, enabled)| {
            let file = hash_file(&directory.join(path.as_str()), || false)
                .map_err(|error| ContentError::Plan(error.to_string()))?;
            Ok((path, file, enabled))
        })
        .collect()
}
