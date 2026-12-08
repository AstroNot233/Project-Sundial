// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{Channel, Dependency, ProjectRecord, VersionRecord};
use axlauncher_domain::content::{ProjectRef, VersionRef};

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
