// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::Cache;
use axlauncher_state::profile::{self, Profile, ResourceKind};

use super::{ContentError, ContentInstance, RefreshTicket, Sha1};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentState {
    Unhashed,
    Unresolved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateState {
    NotApplicable,
    Unchecked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentEntry {
    pub relative_path: String,
    pub enabled: bool,
    pub size_bytes: u64,
    pub sha1: Option<Sha1>,
    pub state: ContentState,
    pub update: UpdateState,
}

impl ContentEntry {
    pub(super) fn local(
        path: &str,
        size_bytes: u64,
        sha1: Option<Sha1>,
        update: UpdateState,
    ) -> Self {
        let enabled =
            profile::toggle_state(ResourceKind::Mod, path).is_some_and(|state| state.enabled);
        let state = if sha1.is_some() {
            ContentState::Unresolved
        } else {
            ContentState::Unhashed
        };
        Self {
            relative_path: path.to_owned(),
            enabled,
            size_bytes,
            sha1,
            state,
            update,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentList {
    pub entries: Vec<ContentEntry>,
    pub refresh: Option<RefreshTicket>,
    pub revision: u64,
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
            profile::toggle_state(ResourceKind::Mod, path.as_str())?;
            Some(ContentEntry::local(
                path.as_str(),
                row.stamp.size,
                row.sha1.clone(),
                update,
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

pub(super) fn local_update_state(profile: &Profile) -> UpdateState {
    let loader = profile.game().and_then(|game| game.loader.as_ref());
    if loader.is_none_or(|loader| {
        matches!(
            loader.kind.trim().to_ascii_lowercase().as_str(),
            "vanilla" | "optifine"
        )
    }) {
        UpdateState::NotApplicable
    } else {
        UpdateState::Unchecked
    }
}
