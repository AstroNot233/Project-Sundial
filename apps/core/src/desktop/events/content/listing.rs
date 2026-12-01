// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{Cache, ContentIndex};
use axlauncher_instance_content::targets::{self, GameTarget};
use axlauncher_state::profile::{self, Game, Profile, ResourceKind};
use axlauncher_storage::DataDir;

use super::{ContentEntry, ContentError, ContentInstance, RefreshTicket, UpdateState};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentList {
    pub entries: Vec<ContentEntry>,
    pub refresh: Option<RefreshTicket>,
    pub revision: u64,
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
