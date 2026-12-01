// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{
    Cache, ContentIndex, Description, ProjectRecord, Target, VersionRecord,
};
use axlauncher_state::profile::{self, Game, Profile, ResourceKind};
use axlauncher_storage::DataDir;

use super::{
    ContentError, ContentInstance, Platform, RefreshTicket, Sha1,
    targets::{self, GameTarget},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentState {
    Unhashed,
    Unresolved,
    Unmatched,
    Identified(Platform),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateState {
    NotApplicable,
    Unchecked,
    UpToDate {
        stale: bool,
    },
    Available {
        version: Box<VersionRecord>,
        stale: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentEntry {
    pub relative_path: String,
    pub enabled: bool,
    pub size_bytes: u64,
    pub sha1: Option<Sha1>,
    pub state: ContentState,
    pub update: UpdateState,
    pub project: Option<ProjectRecord>,
    pub version: Option<VersionRecord>,
    pub latest: Option<VersionRecord>,
    pub project_stale: bool,
    pub icon: Option<std::path::PathBuf>,
}

/// The catalog fields displayed together for a content entry.
#[non_exhaustive]
pub struct CatalogDetails<'a> {
    pub project_name: Option<&'a str>,
    pub authors: &'a [String],
    pub installed: Option<&'a str>,
    pub latest: Option<&'a str>,
    pub update: &'a UpdateState,
    pub icon: Option<&'a std::path::Path>,
}

impl ContentEntry {
    pub fn catalog_details(&self) -> CatalogDetails<'_> {
        CatalogDetails {
            project_name: self.project.as_ref().map(|project| project.name.as_str()),
            authors: self
                .project
                .as_ref()
                .map_or(&[], |project| &project.authors),
            installed: self.version.as_ref().map(|version| version.label.as_str()),
            latest: self.latest.as_ref().map(|version| version.label.as_str()),
            update: &self.update,
            icon: self.icon.as_deref(),
        }
    }

    pub(super) fn local(
        path: &str,
        size_bytes: u64,
        sha1: Option<Sha1>,
        enabled: bool,
        update: UpdateState,
    ) -> Self {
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
            project: None,
            version: None,
            latest: None,
            project_stale: false,
            icon: None,
        }
    }

    fn identify(&mut self, description: Description) {
        if let Some(platform) = description.platform {
            self.state = ContentState::Identified(platform);
        } else if description.unmatched {
            self.state = ContentState::Unmatched;
        }
        self.version = description.installed;
        self.project = description.project;
        self.latest = description.latest;
        self.project_stale = description.project_stale;
        if description.update_checked {
            let stale = description.update_stale;
            self.update = match description.update {
                Some(version) => UpdateState::Available {
                    version: Box::new(version),
                    stale,
                },
                None => UpdateState::UpToDate { stale },
            };
        }
    }

    fn read_metadata(entries: &mut [Self], index: &ContentIndex, target: Option<&Target>) {
        let hashes: Vec<_> = entries
            .iter()
            .filter_map(|entry| entry.sha1.clone())
            .collect();
        if hashes.is_empty() {
            return;
        }
        let Ok(metadata) = index.describe(&hashes, target) else {
            return;
        };
        for (entry, description) in entries
            .iter_mut()
            .filter(|entry| entry.sha1.is_some())
            .zip(metadata)
        {
            entry.identify(description);
            entry.icon = entry
                .project
                .as_ref()
                .and_then(|project| index.project_icon(&project.reference).ok().flatten());
        }
    }
}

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
