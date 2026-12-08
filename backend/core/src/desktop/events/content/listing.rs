// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeSet, io, path::PathBuf};

use axlauncher_content_index::{Cache, CacheRow, ContentIndex, ContentPath, Target};
use axlauncher_domain::pack::PackLock;
use axlauncher_instance_content::PackOwnership;
use axlauncher_state::profile::{self, ResourceKind};
use axlauncher_storage::DataDir;

use crate::desktop::content_catalog::SearchTarget;

use super::{
    ContentEntry, ContentError, ContentInstance, DesktopContent, ProjectRef, RefreshTicket,
    UpdateState, runtime,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentList {
    pub entries: Vec<ContentEntry>,
    pub refresh: Option<RefreshTicket>,
    pub revision: u64,
}

impl DesktopContent {
    /// Enabled catalog projects and their known counterparts for instance Discover.
    pub async fn installed_projects(
        &self,
        instance: &ContentInstance,
    ) -> Result<BTreeSet<ProjectRef>, ContentError> {
        let list = self.list(instance).await?;
        let data = self.data.clone();
        runtime()
            .ok_or(ContentError::Runtime)?
            .spawn_blocking(move || installed_projects(&data, list))
            .await
            .map_err(|_| ContentError::Runtime)
    }

    /// The supported catalog filters for an instance, including installed shader loaders.
    pub async fn browse_targets(
        &self,
        instance: &ContentInstance,
    ) -> Result<Vec<(ResourceKind, SearchTarget)>, ContentError> {
        self.read_location(instance, ContentInstance::browse_targets)
            .await
    }

    /// Local saves eligible for data pack installation in this instance.
    pub async fn data_pack_worlds(
        &self,
        instance: &ContentInstance,
    ) -> Result<Vec<String>, ContentError> {
        self.read_location(instance, ContentInstance::data_pack_worlds)
            .await
    }

    async fn read_location<T: Send + 'static>(
        &self,
        instance: &ContentInstance,
        read: fn(&ContentInstance) -> Result<T, ContentError>,
    ) -> Result<T, ContentError> {
        if !instance.belongs_to(&self.data) {
            return Err(ContentError::InstanceChanged);
        }
        let instance = instance.clone();
        runtime()
            .ok_or(ContentError::Runtime)?
            .spawn_blocking(move || read(&instance))
            .await
            .map_err(|_| ContentError::Runtime)?
    }

    /// The current location of an indexed archive, validated without catalog access.
    pub fn entry_path(
        &self,
        instance: &ContentInstance,
        relative_path: &str,
    ) -> Result<PathBuf, ContentError> {
        if !instance.belongs_to(&self.data) {
            return Err(ContentError::InstanceChanged);
        }
        instance.target()?;
        let path = ContentPath::new(relative_path.to_owned()).map_err(io::Error::other)?;
        if instance.read_cache()?.get(&path).is_none() {
            return Err(io::Error::from(io::ErrorKind::NotFound).into());
        }
        self.content_location(instance, Some(relative_path))
    }

    /// The existing mods directory of the selected instance.
    pub fn mods_path(&self, instance: &ContentInstance) -> Result<PathBuf, ContentError> {
        self.content_location(instance, None)
    }

    fn content_location(
        &self,
        instance: &ContentInstance,
        relative: Option<&str>,
    ) -> Result<PathBuf, ContentError> {
        instance
            .location(&self.data, relative)
            .map_err(|error| match error {
                profile::ContentFileError::InstanceChanged => ContentError::InstanceChanged,
                error => io::Error::other(error).into(),
            })
    }
}

fn installed_projects(data: &DataDir, list: ContentList) -> BTreeSet<ProjectRef> {
    let mut installed: BTreeSet<_> = list
        .entries
        .iter()
        .filter(|entry| entry.enabled)
        .flat_map(|entry| entry.identities().cloned())
        .collect();
    let pairs = match super::equivalences::project_pairs(data) {
        Ok(pairs) => pairs,
        Err(error) => {
            tracing::warn!(%error, "could not load installed content counterparts");
            return installed;
        }
    };
    for (left, right) in pairs {
        if installed.contains(&left) {
            installed.insert(right);
        } else if installed.contains(&right) {
            installed.insert(left);
        }
    }
    installed
}

pub(super) fn with_metadata(
    mut list: ContentList,
    data: &DataDir,
    instance: &ContentInstance,
) -> ContentList {
    let target = instance.target().ok().flatten();
    match instance.read_pack_lock() {
        Ok(Some(lock)) => apply_pack_lock(&mut list.entries, &lock),
        Ok(None) => (),
        Err(error) => tracing::warn!(%error, "could not read the instance pack lock"),
    }
    ContentEntry::read_metadata(&mut list.entries, &ContentIndex::new(data), target.as_ref());
    list
}

pub(super) fn cached_entries(
    instance: &ContentInstance,
) -> Result<Vec<ContentEntry>, ContentError> {
    let target = instance.target()?;
    let cache = instance.read_cache()?;
    let update = local_update_state(target.as_ref());
    let mut entries = cached_content(&cache)
        .map(|(path, row, kind, enabled)| {
            ContentEntry::local(
                path.as_str(),
                kind,
                row.stamp.size,
                row.sha1.clone(),
                enabled,
                update.clone(),
            )
        })
        .collect::<Vec<_>>();
    if let Some(lock) = instance.read_pack_lock()? {
        apply_pack_lock(&mut entries, &lock);
    }
    Ok(entries)
}

fn apply_pack_lock(entries: &mut [ContentEntry], lock: &PackLock) {
    for entry in entries {
        let path = enabled_path(entry.kind(), &entry.relative_path).into_owned();
        entry.apply_pack_lock(Some(lock), &path);
    }
}

pub(super) fn is_pack_owned(lock: Option<&PackLock>, relative: &str) -> bool {
    let Some(kind) = profile::content_kind(relative) else {
        return false;
    };
    PackOwnership::from_lock(lock, &enabled_path(kind, relative), None).is_locked()
}

fn enabled_path(kind: ResourceKind, relative: &str) -> std::borrow::Cow<'_, str> {
    match profile::toggle_state(kind, relative) {
        Some(toggle) if !toggle.enabled => std::borrow::Cow::Owned(toggle.counterpart),
        _ => std::borrow::Cow::Borrowed(relative),
    }
}

pub(super) fn cached_content(
    cache: &Cache,
) -> impl Iterator<Item = (&ContentPath, &CacheRow, ResourceKind, bool)> {
    cache.entries().filter_map(|(path, row)| {
        let kind = profile::content_kind(path.as_str())?;
        let state = profile::toggle_state(kind, path.as_str())?;
        Some((path, row, kind, state.enabled))
    })
}

pub(super) fn cached_mods(cache: &Cache) -> impl Iterator<Item = (&ContentPath, &CacheRow, bool)> {
    cached_content(cache).filter_map(|(path, row, kind, enabled)| {
        (kind == ResourceKind::Mod).then_some((path, row, enabled))
    })
}

pub(super) fn local_update_state(target: Option<&Target>) -> UpdateState {
    if target.is_some() {
        UpdateState::Unchecked
    } else {
        UpdateState::NotApplicable
    }
}
