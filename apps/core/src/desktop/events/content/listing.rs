// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{io, path::PathBuf};

use axlauncher_content_index::{Cache, ContentIndex, ContentPath, Platform};
use axlauncher_instance_content::operations::{CandidateScope, VersionCandidate, candidates};
use axlauncher_instance_content::targets::{self, GameTarget};
use axlauncher_state::profile::{self, Game, Profile, ResourceKind};
use axlauncher_storage::DataDir;
use axlauncher_worker::modrinth::DesktopModrinth;

use crate::desktop::curseforge::DesktopCurseForge;

use super::{
    ContentEntry, ContentError, ContentInstance, DesktopContent, RefreshTicket, UpdateState,
    adapters::{ModrinthPort, on_remote},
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
                error => ContentError::Io(io::Error::other(error)),
            },
        )
    }

    /// Provider versions for the selected indexed file and instance target.
    pub async fn versions(
        &self,
        instance: &ContentInstance,
        relative_path: &str,
        scope: CandidateScope,
    ) -> Result<Vec<VersionCandidate>, ContentError> {
        let list = self.list(instance).await?;
        let instance = instance.clone();
        let data = self.data.clone();
        let relative_path = relative_path.to_owned();
        on_remote(move || list_versions(data, instance, list, relative_path, scope)).await
    }
}

async fn list_versions(
    data: DataDir,
    instance: ContentInstance,
    list: ContentList,
    relative_path: String,
    scope: CandidateScope,
) -> Result<Vec<VersionCandidate>, ContentError> {
    let profile = read_profile(&instance)?;
    let target = profile
        .game()
        .and_then(|game| targets::target(&game_target(game)));
    let entry = list
        .entries
        .iter()
        .find(|entry| entry.relative_path == relative_path)
        .ok_or_else(|| ContentError::Catalog("the content entry is missing".into()))?;
    let platform = entry
        .catalog_details()
        .project
        .and_then(|project| project.platform());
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
        entry,
        &list.entries,
        target.as_ref(),
        scope,
    )
    .await
    .map_err(|error| ContentError::Catalog(error.to_string()))
}

pub(super) fn with_metadata(
    mut list: ContentList,
    data: &DataDir,
    instance: &ContentInstance,
) -> ContentList {
    let target = read_profile(instance).ok().and_then(|profile| {
        profile
            .game()
            .and_then(|game| targets::target(&game_target(game)))
    });
    ContentEntry::read_metadata(&mut list.entries, &ContentIndex::new(data), target.as_ref());
    list
}

pub(super) fn cached_entries(
    instance: &ContentInstance,
) -> Result<Vec<ContentEntry>, ContentError> {
    let profile = read_profile(instance)?;
    let cache = Cache::read(instance.directory())?;
    let update = local_update_state(&profile);
    Ok(cache
        .entries()
        .filter_map(|(path, row)| {
            let state = profile::toggle_state(ResourceKind::Mod, path.as_str())?;
            Some(ContentEntry::local(
                path.as_str(),
                row.stamp.size,
                row.sha1.clone(),
                state.enabled,
                update.clone(),
            ))
        })
        .collect())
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

pub(super) fn game_target(game: &Game) -> GameTarget {
    GameTarget {
        minecraft: game.minecraft.clone(),
        loader: game.loader.as_ref().map(|loader| loader.kind.clone()),
    }
}

pub(super) fn local_update_state(profile: &Profile) -> UpdateState {
    if profile
        .game()
        .and_then(|game| targets::target(&game_target(game)))
        .is_some()
    {
        UpdateState::Unchecked
    } else {
        UpdateState::NotApplicable
    }
}
