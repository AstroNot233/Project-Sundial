// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::Platform;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

use axlauncher_content_index::ContentIndex;
use axlauncher_instance_content::operations::{
    PublishedVersion, VersionPage, VersionQuery, VersionSelection, candidates, published_versions,
};
use axlauncher_storage::DataDir;
use axlauncher_worker::modrinth::DesktopModrinth;

use crate::desktop::curseforge::DesktopCurseForge;

use super::{
    ContentError, ContentInstance, ContentSelection, DesktopContent, VersionRef,
    adapters::{ModrinthPort, on_remote},
    listing::cached_mods,
};

impl DesktopContent {
    /// Provider versions for the selected indexed file and instance target.
    pub async fn versions(
        &self,
        instance: &ContentInstance,
        selected: &ContentSelection,
        query: VersionQuery,
    ) -> Result<VersionPage, ContentError> {
        if !instance.belongs_to(&self.data) {
            return Err(ContentError::InstanceChanged);
        }
        let instance = instance.clone();
        let data = self.data.clone();
        let selected = selected.clone();
        on_remote(move || list_versions(data, instance, selected, query)).await
    }
}

async fn list_versions(
    data: DataDir,
    instance: ContentInstance,
    selected: ContentSelection,
    query: VersionQuery,
) -> Result<VersionPage, ContentError> {
    let target = instance.target()?;
    let selection = read_version_selection(&ContentIndex::new(&data), &instance, &selected)?;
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
    selected: &ContentSelection,
) -> Result<VersionSelection, ContentError> {
    let cache = instance.read_cache()?;
    let path = &selected.relative_path;
    let changed = || io::Error::other("the selected file changed; refresh the content list");
    let expected = selected.stamp(&cache).ok_or_else(changed)?;
    let file =
        axlauncher_state::profile::content_file_location(instance.game_directory(), Some(path))
            .map_err(|_| changed())?;
    let metadata = file.symlink_metadata()?;
    if !metadata.is_file()
        || metadata.len() != expected.size
        || metadata.modified()? != expected.modified
    {
        return Err(changed().into());
    }
    VersionSelection::read(
        index,
        path,
        cached_mods(&cache).map(|(path, row, enabled)| (path.as_str(), row.sha1.as_ref(), enabled)),
    )
    .map_err(|error| ContentError::Catalog(error.to_string()))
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
