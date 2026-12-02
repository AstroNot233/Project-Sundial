// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axlauncher_content_index::{Cache, ContentIndex, Lookup, Platform, VersionRecord};
use axlauncher_instance_content::operations::{
    DownloadSource, PublishedVersion, VersionPage, VersionQuery, VersionSelection, candidates,
    published_versions,
};
use axlauncher_storage::DataDir;
use axlauncher_worker::modrinth::DesktopModrinth;

use crate::desktop::curseforge::DesktopCurseForge;

use super::{
    ContentEntry, ContentError, ContentInstance, ContentList, DesktopContent, VersionRef,
    adapters::{ModrinthPort, on_remote},
    listing::{cached_mods, content_target, read_profile},
};

impl DesktopContent {
    /// Provider versions for the selected indexed file and instance target.
    pub async fn versions(
        &self,
        instance: &ContentInstance,
        relative_path: &str,
        query: VersionQuery,
    ) -> Result<VersionPage, ContentError> {
        if !instance.belongs_to(&self.data) {
            return Err(ContentError::InstanceChanged);
        }
        let snapshot = self.tasks.snapshot(instance);
        let instance = instance.clone();
        let data = self.data.clone();
        let relative_path = relative_path.to_owned();
        on_remote(move || list_versions(data, instance, snapshot, relative_path, query)).await
    }
}

async fn list_versions(
    data: DataDir,
    instance: ContentInstance,
    snapshot: Option<Arc<ContentList>>,
    relative_path: String,
    query: VersionQuery,
) -> Result<VersionPage, ContentError> {
    let target = content_target(&read_profile(&instance)?);
    let selection = read_version_selection(
        &ContentIndex::new(&data),
        &instance,
        snapshot.as_deref(),
        &relative_path,
    )?;
    drop(snapshot);
    let platform = selection.platform();
    let modrinth = match platform {
        Some(Platform::Modrinth) => Some(
            DesktopModrinth::new(data).map_err(|error| ContentError::Catalog(error.to_string()))?,
        ),
        _ => None,
    };
    let _lease = modrinth.as_ref().map(DesktopModrinth::hold);
    let port = modrinth.as_ref().map(ModrinthPort);
    candidates(
        port.as_ref(),
        &DesktopCurseForge,
        &selection,
        target.as_ref(),
        query,
    )
    .await
    .map_err(|error| ContentError::Catalog(error.to_string()))
}

fn read_version_selection(
    index: &ContentIndex,
    instance: &ContentInstance,
    snapshot: Option<&ContentList>,
    path: &str,
) -> Result<VersionSelection, ContentError> {
    let selected = match snapshot {
        Some(list) => ContentEntry::version_selection(index, path, &list.entries),
        None => {
            let cache = Cache::read(instance.directory())?;
            VersionSelection::read(
                index,
                path,
                cached_mods(&cache)
                    .map(|(path, row, enabled)| (path.as_str(), row.sha1.as_ref(), enabled)),
            )
        }
    };
    selected.map_err(|error| ContentError::Catalog(error.to_string()))
}

pub(super) async fn fetch_versions(
    data: &DataDir,
    versions: &[VersionRef],
) -> BTreeMap<VersionRef, Result<PublishedVersion, String>> {
    let references: BTreeSet<_> = versions.iter().cloned().collect();
    let modern = references
        .iter()
        .any(|version| version.platform() == Some(Platform::Modrinth))
        .then(|| DesktopModrinth::new(data.clone()))
        .transpose();
    let client = modern.as_ref().ok().and_then(Option::as_ref);
    let _lease = client.map(DesktopModrinth::hold);
    let port = client.map(ModrinthPort);
    let mut result = published_versions(port.as_ref(), &DesktopCurseForge, &references).await;
    if let Err(error) = &modern {
        for (_, value) in result
            .iter_mut()
            .filter(|(reference, _)| reference.platform() == Some(Platform::Modrinth))
        {
            *value = Err(error.to_string());
        }
    }
    result
}

pub(super) fn cache_verified_versions(
    data: &DataDir,
    downloads: impl IntoIterator<Item = (VersionRecord, DownloadSource)>,
) {
    let mut versions = Vec::new();
    let mut lookups = Vec::new();
    for (record, source) in downloads {
        if let (Some(sha1), Some(platform)) = (source.verified_sha1(), record.reference.platform())
        {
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
    if let Err(error) = ContentIndex::new(data)
        .session()
        .and_then(|session| session.store(&versions, &[], &lookups, &[]))
    {
        tracing::debug!(%error, "could not cache verified mod downloads");
    }
}
