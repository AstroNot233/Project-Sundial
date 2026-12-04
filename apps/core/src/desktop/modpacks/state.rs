// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Shared the execution context, staged plan and outcomes between the handle
//! and the worker-facing installation flow.

use std::collections::BTreeMap;
use std::path::PathBuf;

use axlauncher_state::{
    MinecraftRoot,
    profile::{Game, ProfileFolderName},
};
use axlauncher_storage::DataDir;

use super::acquisition::StagedPack;
use super::types::ManualFilePrompt;
use crate::desktop::events::DesktopEvents;
use crate::desktop::settings::DownloadOptions;

pub(super) struct RunContext {
    pub(super) data: DataDir,
    pub(super) events: DesktopEvents,
    pub(super) task: crate::desktop::downloads::TaskStages,
    pub(super) minecraft: Option<(MinecraftRoot, String)>,
}

pub(super) struct PendingInstall {
    pub(super) pack: StagedPack,
    pub(super) game: Game,
    pub(super) version: Option<String>,
    pub(super) game_attempted: bool,
}

pub(super) struct InstallInputs {
    pub(super) folder: ProfileFolderName,
    pub(super) local: BTreeMap<String, PathBuf>,
    pub(super) options: DownloadOptions,
}

pub(super) enum Completed {
    Installed {
        root_data_packs: bool,
    },
    NeedsFiles {
        pending: Box<PendingInstall>,
        files: Vec<ManualFilePrompt>,
        error: Option<String>,
    },
    Failed(String),
    Cancelled,
}
