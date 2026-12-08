// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use axlauncher_state::MinecraftRoot;
use axlauncher_storage::DataDir;

use super::{
    CatalogPack, ModpackInspectView, ModpackResume, PackUpdate, ReviewDecision, catalog::Selection,
};
use crate::desktop::content_catalog::Provider;
use crate::desktop::{content::ContentInstance, data::DataRoot, settings::DownloadOptions};

#[derive(Clone)]
pub(super) enum Source {
    New {
        data: DataDir,
        pack: ModpackInspectView,
        selected: BTreeSet<String>,
        automatic: bool,
        minecraft: Option<MinecraftRoot>,
    },
    Catalog {
        data: DataDir,
        pack: Selection,
        automatic: bool,
        minecraft: Option<MinecraftRoot>,
    },
    Upgrade {
        data: DataDir,
        instance: ContentInstance,
        update: Box<PackUpdate>,
    },
    Resume {
        resume: ModpackResume,
        choice: ResumeChoice,
    },
}

#[derive(Clone)]
pub(super) enum ResumeChoice {
    Files { skip_manual: bool },
    Options(BTreeSet<String>),
    Review(ReviewDecision),
    EditUpgradeOptions,
}

/// Inputs for a fresh or resumed attempt, with no backend execution handles.
#[derive(Clone)]
pub struct ModpackRequest {
    pub(super) source: Source,
    pub(super) folder: String,
    pub(super) options: DownloadOptions,
    pub(super) local: BTreeMap<String, PathBuf>,
}

impl ModpackRequest {
    /// Editing options keeps the acquired archive and invalidates the current review.
    pub fn edit_upgrade_options(
        resume: ModpackResume,
        folder: String,
        options: DownloadOptions,
    ) -> Self {
        Self {
            source: Source::Resume {
                resume,
                choice: ResumeChoice::EditUpgradeOptions,
            },
            folder,
            options,
            local: BTreeMap::new(),
        }
    }

    /// Starts a reviewed in-place update of a linked workspace profile.
    pub fn upgrade(
        data: DataRoot,
        instance: ContentInstance,
        update: PackUpdate,
        options: DownloadOptions,
    ) -> Self {
        let folder = instance
            .directory()
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_owned();
        Self {
            source: Source::Upgrade {
                data: data.0,
                instance,
                update: Box::new(update),
            },
            folder,
            options,
            local: BTreeMap::new(),
        }
    }

    /// Applies decisions to the exact review that produced this resume token.
    pub fn confirm_review(
        resume: ModpackResume,
        decision: ReviewDecision,
        folder: String,
        options: DownloadOptions,
    ) -> Self {
        Self {
            source: Source::Resume {
                resume,
                choice: ResumeChoice::Review(decision),
            },
            folder,
            options,
            local: BTreeMap::new(),
        }
    }

    pub fn catalog(
        data: DataRoot,
        pack: CatalogPack,
        automatic: bool,
        folder: String,
        options: DownloadOptions,
        minecraft: Option<MinecraftRoot>,
    ) -> Self {
        Self {
            source: Source::Catalog {
                data: data.0,
                pack: Selection::Exact(pack),
                automatic,
                minecraft,
            },
            folder,
            options,
            local: BTreeMap::new(),
        }
    }

    /// Resolves a downloadable release after admitting the installation task.
    pub fn catalog_latest(
        data: DataRoot,
        provider: Provider,
        project_id: String,
        folder: String,
        options: DownloadOptions,
        minecraft: Option<MinecraftRoot>,
    ) -> Self {
        Self {
            source: Source::Catalog {
                data: data.0,
                pack: Selection::Latest {
                    provider,
                    project_id,
                },
                automatic: true,
                minecraft,
            },
            folder,
            options,
            local: BTreeMap::new(),
        }
    }

    pub fn choose_options(
        resume: ModpackResume,
        selected: BTreeSet<String>,
        folder: String,
        options: DownloadOptions,
    ) -> Self {
        Self {
            source: Source::Resume {
                resume,
                choice: ResumeChoice::Options(selected),
            },
            folder,
            options,
            local: BTreeMap::new(),
        }
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    pub fn install(
        data: impl Into<DataRoot>,
        pack: ModpackInspectView,
        selected: BTreeSet<String>,
        automatic: bool,
        folder: String,
        options: DownloadOptions,
        minecraft: Option<MinecraftRoot>,
    ) -> Self {
        Self {
            source: Source::New {
                data: data.into().0,
                pack,
                selected,
                automatic,
                minecraft,
            },
            folder,
            options,
            local: BTreeMap::new(),
        }
    }

    pub fn resume(
        resume: ModpackResume,
        folder: String,
        options: DownloadOptions,
        local: BTreeMap<String, PathBuf>,
    ) -> Self {
        Self {
            source: Source::Resume {
                resume,
                choice: ResumeChoice::Files { skip_manual: false },
            },
            folder,
            options,
            local,
        }
    }

    pub fn skip_manual(resume: ModpackResume, folder: String, options: DownloadOptions) -> Self {
        Self {
            source: Source::Resume {
                resume,
                choice: ResumeChoice::Files { skip_manual: true },
            },
            folder,
            options,
            local: BTreeMap::new(),
        }
    }
}
