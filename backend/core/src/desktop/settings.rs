// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop settings: the async facade, the command handler and the owner
//! configuration used at bootstrap.

mod command;
pub(crate) mod configuration;
mod facade;
mod finalize;
mod roots;

pub use super::downloads::DownloadOptions;
pub use axlauncher_domain::{
    memory::{MaximumHeap, MemoryAllocation},
    normalize_game_language,
};
pub use axlauncher_state::locations::{PendingWorkspace, WorkspaceAction, WorkspaceStage};
pub use axlauncher_state::{
    DownloadSource, LauncherLanguage, MinecraftRoot, SETTINGS_SCHEMA_VERSION, SourcePreference,
    ThemeChoice,
};
pub use axlauncher_worker::instance_settings::GlobalHeap;
pub use command::{
    SettingsChangeView, SettingsCommandError, SettingsCommitted, SettingsOutcome, SettingsReply,
    SettingsRequest, SettingsRequestSettled,
};
pub use configuration::{
    DataDirectorySummary, ServiceSourceOptions, SettingsOriginView, SettingsSnapshot,
};
pub use facade::{SettingsCancellation, SettingsClient, fallen_proxy};
