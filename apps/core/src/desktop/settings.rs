// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop settings: the async facade, the command handler and the owner
//! configuration used at bootstrap.

mod command;
pub(crate) mod configuration;
mod facade;
mod finalize;
mod roots;

pub use axlauncher_domain::{
    memory::{MaximumHeap, MemoryAllocation},
    normalize_game_language,
};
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
pub use facade::{DownloadOptions, SettingsCancellation, SettingsClient, fallen_proxy};

/// The upper bound for a manual heap in the desktop memory editor.
pub fn memory_limit_mib(saved: MaximumHeap) -> u32 {
    const BYTES_PER_MIB: u64 = 1024 * 1024;
    let total = axlauncher_storage::PhysicalMemory::read().total_bytes() / BYTES_PER_MIB;
    u32::try_from(total)
        .unwrap_or(u32::MAX)
        .max(saved.mib())
        .max(MaximumHeap::MINIMUM_MIB + 1)
}
