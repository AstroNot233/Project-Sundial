// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use axlauncher_state::MinecraftRoot;
use axlauncher_storage::DataDir;

use super::{CatalogPack, ModpackInspectView, ModpackResume};
use crate::desktop::{data::DataRoot, settings::DownloadOptions};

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
        pack: CatalogPack,
        automatic: bool,
        minecraft: Option<MinecraftRoot>,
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
                pack,
                automatic,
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
