// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};
use std::collections::{BTreeMap, BTreeSet};

use axlauncher_content_index::{
    Channel, ContentIndex, Dependency, DependencyKind, Description, IndexError, ProjectRecord,
    Sha1, Target, VersionRecord,
};
use axlauncher_domain::ResourceKind;
mod pack;
pub use pack::PackOwnership;

/// Project identity and presentation fields for instance content.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ProjectSummary {
    pub reference: ProjectRef,
    pub slug: String,
    pub name: String,
    pub authors: Vec<String>,
}

impl From<&ProjectRecord> for ProjectSummary {
    fn from(record: &ProjectRecord) -> Self {
        Self {
            reference: record.reference.clone(),
            slug: record.slug.clone(),
            name: record.name.clone(),
            authors: record.authors.clone(),
        }
    }
}

/// Version identity and compatibility fields for instance content.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct VersionSummary {
    pub reference: VersionRef,
    pub label: String,
    pub channel: Channel,
    pub published_at: i64,
    pub loaders: Vec<String>,
    pub game_versions: Vec<String>,
    pub dependencies: Vec<Dependency>,
}

impl From<&VersionRecord> for VersionSummary {
    fn from(record: &VersionRecord) -> Self {
        Self {
            reference: record.reference.clone(),
            label: record.label.clone(),
            channel: record.channel,
            published_at: record.published_at,
            loaders: record.loaders.clone(),
            game_versions: record.game_versions.clone(),
            dependencies: record.dependencies.clone(),
        }
    }
}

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
        version: Box<VersionSummary>,
        stale: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentEntry {
    kind: ResourceKind,
    pub relative_path: String,
    identities: Vec<ProjectRef>,
    /// The archive's filename state according to the launcher suffix.
    pub enabled: bool,
    pub size_bytes: u64,
    pub sha1: Option<Sha1>,
    pub state: ContentState,
    pub update: UpdateState,
    pub pack: PackOwnership,
    pub project: Option<ProjectSummary>,
    pub version: Option<VersionSummary>,
    pub latest: Option<VersionSummary>,
    pub project_stale: bool,
    pub icon: Option<std::path::PathBuf>,
    pub required_by: Vec<String>,
}

/// The catalog fields displayed together for a content entry.
#[non_exhaustive]
pub struct CatalogDetails<'a> {
    pub project: Option<&'a ProjectRef>,
    pub project_name: Option<&'a str>,
    pub authors: &'a [String],
    pub installed: Option<&'a str>,
    pub installed_ref: Option<&'a VersionRef>,
    pub latest: Option<&'a str>,
    pub update: &'a UpdateState,
    pub icon: Option<&'a std::path::Path>,
}

impl ContentEntry {
    pub(crate) fn enabled_sha1(&self) -> Option<&Sha1> {
        self.sha1.as_ref().filter(|_| self.enabled)
    }

    pub fn catalog_details(&self) -> CatalogDetails<'_> {
        CatalogDetails {
            project: self.project.as_ref().map(|project| &project.reference),
            project_name: self.project.as_ref().map(|project| project.name.as_str()),
            authors: self
                .project
                .as_ref()
                .map_or(&[], |project| &project.authors),
            installed: self.version.as_ref().map(|version| version.label.as_str()),
            installed_ref: self.version.as_ref().map(|version| &version.reference),
            latest: self.latest.as_ref().map(|version| version.label.as_str()),
            update: &self.update,
            icon: self.icon.as_deref(),
        }
    }

    pub fn local(
        path: &str,
        kind: ResourceKind,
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
            kind,
            relative_path: path.to_owned(),
            identities: Vec::new(),
            enabled,
            size_bytes,
            sha1,
            state,
            pack: PackOwnership::User,
            update: if kind == ResourceKind::Mod {
                update
            } else {
                UpdateState::NotApplicable
            },
            project: None,
            version: None,
            latest: None,
            project_stale: false,
            icon: None,
            required_by: Vec::new(),
        }
    }

    pub fn kind(&self) -> ResourceKind {
        self.kind
    }

    pub fn identities(&self) -> impl Iterator<Item = &ProjectRef> {
        self.identities.iter()
    }

    fn identify(&mut self, description: Description) {
        self.identities = description.identities;
        if let Some(platform) = description.platform {
            self.state = ContentState::Identified(platform);
        } else if description.unmatched {
            self.state = ContentState::Unmatched;
        }
        self.version = description.installed.as_ref().map(VersionSummary::from);
        self.project = description.project.as_ref().map(ProjectSummary::from);
        self.latest = description.latest.as_ref().map(VersionSummary::from);
        self.project_stale = description.project_stale;
        if self.kind == ResourceKind::Mod && description.update_checked && !self.pack.is_locked() {
            let stale = description.update_stale;
            self.update = match description.update {
                Some(version) => UpdateState::Available {
                    version: Box::new(VersionSummary::from(&version)),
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
        let Ok(session) = index.session() else {
            return;
        };
        let Ok(metadata) = session.describe(&hashes, target) else {
            return;
        };
        let projects: Vec<_> = metadata
            .iter()
            .filter_map(|entry| {
                entry
                    .project
                    .as_ref()
                    .map(|project| project.reference.clone())
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let icons = session.project_icons(&projects).unwrap_or_default();
        for (entry, description) in entries
            .iter_mut()
            .filter(|entry| entry.sha1.is_some())
            .zip(metadata)
        {
            entry.identify(description);
            entry.icon = entry
                .project
                .as_ref()
                .and_then(|project| icons.get(&project.reference).cloned());
        }
        apply_dependents(entries);
    }

    /// The selected file and enabled projects from a refresh snapshot.
    pub fn version_selection(
        index: &ContentIndex,
        path: &str,
        entries: &[Self],
    ) -> Result<VersionSelection, VersionSelectionError> {
        VersionSelection::read(
            index,
            path,
            entries
                .iter()
                .filter(|entry| entry.kind == ResourceKind::Mod)
                .map(|entry| {
                    (
                        entry.relative_path.as_str(),
                        entry.sha1.as_ref(),
                        entry.enabled,
                    )
                }),
        )
    }
}

#[derive(Debug, thiserror::Error)]
pub enum VersionSelectionError {
    #[error("the content entry is missing")]
    MissingEntry,
    #[error("the content has no recognized project")]
    UnknownProject,
    #[error(transparent)]
    Index(#[from] IndexError),
}

/// The selected version and the enabled project identities used for dependency checks.
pub struct VersionSelection {
    project: ProjectRef,
    installed: VersionRef,
    enabled: BTreeSet<ProjectRef>,
}

impl VersionSelection {
    /// Reads the selected version and enabled project identities in one index session.
    pub fn read<'a>(
        index: &ContentIndex,
        path: &str,
        files: impl IntoIterator<Item = (&'a str, Option<&'a Sha1>, bool)>,
    ) -> Result<Self, VersionSelectionError> {
        let mut selected = None;
        let mut enabled = Vec::new();
        for (file, hash, active) in files {
            selected = (file == path).then_some(hash).or(selected);
            enabled.extend(hash.filter(|_| active).cloned());
        }
        let selected = selected
            .ok_or(VersionSelectionError::MissingEntry)?
            .ok_or(VersionSelectionError::UnknownProject)?;
        let hashes: Vec<_> = std::iter::once(selected.clone()).chain(enabled).collect();
        let mut matches = index.session()?.installed_matches(&hashes)?.into_iter();
        let selected = matches
            .next()
            .flatten()
            .ok_or(VersionSelectionError::UnknownProject)?;
        Ok(Self {
            project: selected.project,
            installed: selected.reference,
            enabled: matches.flatten().map(|entry| entry.project).collect(),
        })
    }

    pub fn platform(&self) -> Option<Platform> {
        self.project.platform()
    }

    pub(crate) fn provider_project(&self) -> Option<(Platform, &ProjectRef)> {
        Some((self.platform()?, &self.project))
    }

    pub(crate) fn is_installed(&self, version: &VersionRef) -> bool {
        &self.installed == version
    }

    pub(crate) fn missing_required(&self, version: &VersionSummary) -> Vec<ProjectRef> {
        missing_required(&self.enabled, version)
    }
}

fn required_projects(version: &VersionSummary) -> impl Iterator<Item = &ProjectRef> {
    version
        .dependencies
        .iter()
        .filter(|dependency| dependency.kind == DependencyKind::Required)
        .filter_map(|dependency| dependency.project.as_ref())
}

fn enabled_versions(
    entries: &[ContentEntry],
) -> impl Iterator<Item = (&ContentEntry, &VersionSummary)> {
    entries
        .iter()
        .filter(|entry| entry.kind == ResourceKind::Mod && entry.enabled)
        .filter_map(|entry| Some((entry, entry.version.as_ref()?)))
}

/// Relative paths of enabled content whose installed version requires a project.
pub fn required_by(entries: &[ContentEntry], project: &ProjectRef) -> Vec<String> {
    enabled_versions(entries)
        .filter(|(_, version)| required_projects(version).any(|reference| reference == project))
        .map(|(entry, _)| entry.relative_path.clone())
        .collect()
}

/// The projects of the enabled, identified files in this instance.
pub fn enabled_projects(entries: &[ContentEntry]) -> BTreeSet<ProjectRef> {
    enabled_versions(entries)
        .filter_map(|(entry, _)| entry.catalog_details().project)
        .cloned()
        .collect()
}

/// Required projects that have no enabled installed entry in this instance.
pub fn missing_required(
    installed: &BTreeSet<ProjectRef>,
    version: &VersionSummary,
) -> Vec<ProjectRef> {
    required_projects(version)
        .filter(|reference| !installed.contains(reference))
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn apply_dependents(entries: &mut [ContentEntry]) {
    let mut dependents = BTreeMap::<ProjectRef, Vec<String>>::new();
    for (entry, version) in enabled_versions(entries) {
        for dependency in required_projects(version).collect::<BTreeSet<_>>() {
            dependents
                .entry(dependency.clone())
                .or_default()
                .push(entry.relative_path.clone());
        }
    }
    for entry in entries {
        entry.required_by = entry
            .catalog_details()
            .project
            .and_then(|project| dependents.get(project))
            .cloned()
            .unwrap_or_default();
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/content/instance_content/src/listing.rs"]
mod tests;
