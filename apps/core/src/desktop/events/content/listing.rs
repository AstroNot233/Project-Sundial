// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{io, path::PathBuf};

use axlauncher_content_index::{Cache, CacheRow, ContentIndex, ContentPath, Target};
use axlauncher_instance_content::targets::{self, GameTarget};
use axlauncher_state::profile::{self, Profile, ResourceKind};
use axlauncher_storage::DataDir;

use super::{
    ContentEntry, ContentError, ContentInstance, DesktopContent, RefreshTicket, UpdateState,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentList {
    pub entries: Vec<ContentEntry>,
    pub refresh: Option<RefreshTicket>,
    pub revision: u64,
}

impl DesktopContent {
    /// The current location of an indexed mod, validated without catalog access.
    pub fn entry_path(
        &self,
        instance: &ContentInstance,
        relative_path: &str,
    ) -> Result<PathBuf, ContentError> {
        if !instance.belongs_to(&self.data) {
            return Err(ContentError::InstanceChanged);
        }
        read_profile(instance)?;
        let path = ContentPath::new(relative_path.to_owned()).map_err(io::Error::other)?;
        if Cache::read(instance.directory())?.get(&path).is_none() {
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
        profile::content_location(&self.data, instance.directory(), &instance.id, relative).map_err(
            |error| match error {
                profile::ContentFileError::InstanceChanged => ContentError::InstanceChanged,
                error => io::Error::other(error).into(),
            },
        )
    }
}

pub(super) fn with_metadata(
    mut list: ContentList,
    data: &DataDir,
    instance: &ContentInstance,
) -> ContentList {
    let target = read_profile(instance)
        .ok()
        .and_then(|profile| content_target(&profile));
    ContentEntry::read_metadata(&mut list.entries, &ContentIndex::new(data), target.as_ref());
    list
}

pub(super) fn cached_entries(
    instance: &ContentInstance,
) -> Result<Vec<ContentEntry>, ContentError> {
    let target = content_target(&read_profile(instance)?);
    let cache = Cache::read(instance.directory())?;
    let update = local_update_state(target.as_ref());
    Ok(cached_mods(&cache)
        .map(|(path, row, enabled)| {
            ContentEntry::local(
                path.as_str(),
                row.stamp.size,
                row.sha1.clone(),
                enabled,
                update.clone(),
            )
        })
        .collect())
}

pub(super) fn cached_mods(cache: &Cache) -> impl Iterator<Item = (&ContentPath, &CacheRow, bool)> {
    cache.entries().filter_map(|(path, row)| {
        let state = profile::toggle_state(ResourceKind::Mod, path.as_str())?;
        Some((path, row, state.enabled))
    })
}

pub(super) fn read_profile(instance: &ContentInstance) -> Result<Profile, ContentError> {
    let directory = instance.directory();
    if !directory
        .symlink_metadata()
        .is_ok_and(|metadata| metadata.file_type().is_dir())
    {
        return Err(ContentError::InstanceChanged);
    }
    profile::read(directory)?
        .filter(|profile| instance.matches(profile))
        .ok_or(ContentError::InstanceChanged)
}

pub(super) fn content_target(profile: &Profile) -> Option<Target> {
    let game = profile.game()?;
    targets::target(&GameTarget {
        minecraft: game.minecraft.clone(),
        loader: game.loader.as_ref().map(|loader| loader.kind.clone()),
    })
}

pub(super) fn local_update_state(target: Option<&Target>) -> UpdateState {
    if target.is_some() {
        UpdateState::Unchecked
    } else {
        UpdateState::NotApplicable
    }
}
