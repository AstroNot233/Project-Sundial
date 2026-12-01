// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{
    ContentIndex, Description, Platform, ProjectRecord, Sha1, Target, VersionRecord,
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

    pub fn local(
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

    pub fn read_metadata(entries: &mut [Self], index: &ContentIndex, target: Option<&Target>) {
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
