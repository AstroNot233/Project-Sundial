// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The read-only settings configuration shared by startup and the settings service.

use std::path::{Path, PathBuf};

use axlauncher_domain::memory::MemoryAllocation;
use axlauncher_state::locations::{Locations, PendingWorkspace, load_locations};
use axlauncher_state::{
    self as state, DownloadSource, LauncherLanguage, MinecraftRoot, SettingsData, SettingsError,
    SettingsOrigin, SourcePreference, ThemeChoice,
};
use axlauncher_storage::{DataDir, DataPath, Document};

/// Where the loaded settings came from, without the owner's private types.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SettingsOriginView {
    Created,
    #[default]
    Stored,
    Quarantined {
        path: PathBuf,
    },
    ReadOnlyOtherSchema {
        found: u32,
    },
}

impl SettingsOriginView {
    pub const fn is_read_only(&self) -> bool {
        matches!(self, Self::ReadOnlyOtherSchema { .. })
    }
}

impl From<SettingsOrigin> for SettingsOriginView {
    fn from(origin: SettingsOrigin) -> Self {
        match origin {
            SettingsOrigin::Created => Self::Created,
            SettingsOrigin::Stored => Self::Stored,
            SettingsOrigin::Quarantined { path } => Self::Quarantined { path },
            SettingsOrigin::ReadOnlyOtherSchema { found } => Self::ReadOnlyOtherSchema { found },
        }
    }
}

/// The three download categories and the account proxy preference.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ServiceSourceOptions {
    metadata: SourcePreference,
    files: SourcePreference,
    maven_central: SourcePreference,
    fallen_proxy: bool,
}

impl ServiceSourceOptions {
    pub const fn preference(&self, source: DownloadSource) -> SourcePreference {
        match source {
            DownloadSource::MinecraftMetadata => self.metadata,
            DownloadSource::MinecraftFiles => self.files,
            DownloadSource::MavenCentral => self.maven_central,
        }
    }

    pub const fn fallen_proxy(&self) -> bool {
        self.fallen_proxy
    }
}

/// The resolved launcher paths shown by the settings environment panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDirectorySummary {
    root: PathBuf,
    workspace: PathBuf,
    profiles: PathBuf,
    game_root: PathBuf,
    versions: PathBuf,
    libraries: PathBuf,
    assets: PathBuf,
    settings_file: PathBuf,
}

impl DataDirectorySummary {
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn workspace(&self) -> &Path {
        &self.workspace
    }

    pub fn profiles(&self) -> &Path {
        &self.profiles
    }

    pub fn game_root(&self) -> &Path {
        &self.game_root
    }

    pub fn versions(&self) -> &Path {
        &self.versions
    }

    pub fn libraries(&self) -> &Path {
        &self.libraries
    }

    pub fn assets(&self) -> &Path {
        &self.assets
    }

    pub fn settings_file(&self) -> &Path {
        &self.settings_file
    }
}

/// A read-only projection of the persisted settings document.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsSnapshot {
    data: SettingsData,
    locations: Locations,
    origin: SettingsOriginView,
    physical_memory_mib: u32,
}

impl SettingsSnapshot {
    pub fn download_options(settings: Option<&Self>) -> super::DownloadOptions {
        let sources = settings.map(Self::service_sources).unwrap_or_default();
        super::DownloadOptions::from_preferences(
            sources.preference(DownloadSource::MinecraftMetadata),
            sources.preference(DownloadSource::MinecraftFiles),
            sources.preference(DownloadSource::MavenCentral),
        )
    }

    pub fn theme(&self) -> ThemeChoice {
        self.data.theme()
    }

    pub fn launcher_language(&self) -> LauncherLanguage {
        self.data.launcher_language()
    }

    pub fn default_game_language(&self) -> &str {
        self.data.default_game_language()
    }

    pub fn workspace(&self) -> Option<&Path> {
        self.locations.workspace()
    }

    pub fn pending_workspace(&self) -> Option<&PendingWorkspace> {
        self.locations.pending_workspace()
    }

    pub fn instance_roots(
        settings: Option<&Self>,
    ) -> impl Iterator<Item = crate::desktop::instance_model::InstanceRoot> + '_ {
        use crate::desktop::instance_model::InstanceRoot;
        let registered = settings.into_iter().flat_map(Self::minecraft_roots);
        std::iter::once(InstanceRoot::Workspace)
            .chain(registered.cloned().map(InstanceRoot::Minecraft))
    }

    pub fn minecraft_roots(&self) -> impl ExactSizeIterator<Item = &MinecraftRoot> {
        self.locations.minecraft_roots()
    }

    pub fn memory(&self) -> MemoryAllocation {
        self.data.memory()
    }

    pub fn physical_memory_mib(&self) -> u32 {
        self.physical_memory_mib
    }

    pub fn download_connections(&self) -> std::num::NonZeroU32 {
        self.data.download_limits().0
    }

    pub fn download_speed_limit(&self) -> Option<std::num::NonZeroU64> {
        self.data.download_limits().1
    }

    /// Whether direct connections resolve public names through DNS over HTTPS.
    pub const fn use_doh(&self) -> bool {
        self.data.use_doh()
    }

    /// Hands transfer limits and name resolution to the clients started next.
    pub(in crate::desktop) fn apply_network_settings(settings: Option<&Self>) {
        let defaults = Self::default();
        let settings = settings.unwrap_or(&defaults);
        crate::desktop::download_transport::configure_limits(
            settings.download_connections(),
            settings.download_speed_limit(),
        );
        axlauncher_worker::configure_dns(if settings.use_doh() {
            axlauncher_network::DnsResolution::Doh
        } else {
            axlauncher_network::DnsResolution::System
        });
    }

    pub fn service_sources(&self) -> ServiceSourceOptions {
        ServiceSourceOptions {
            metadata: self.data.download_source(DownloadSource::MinecraftMetadata),
            files: self.data.download_source(DownloadSource::MinecraftFiles),
            maven_central: self.data.download_source(DownloadSource::MavenCentral),
            fallen_proxy: self.data.use_fallen_proxy(),
        }
    }

    pub fn origin(&self) -> &SettingsOriginView {
        &self.origin
    }

    pub fn is_read_only(&self) -> bool {
        self.origin.is_read_only()
    }

    pub(crate) fn from_state(
        data: SettingsData,
        origin: SettingsOrigin,
        locations: Locations,
    ) -> Self {
        const BYTES_PER_MIB: u64 = 1024 * 1024;
        let physical_memory = axlauncher_storage::PhysicalMemory::read();
        Self {
            data,
            locations,
            origin: origin.into(),
            physical_memory_mib: u32::try_from(physical_memory.total_bytes() / BYTES_PER_MIB)
                .unwrap_or(u32::MAX),
        }
    }

    #[cfg(test)]
    pub(crate) fn data_mut(&mut self) -> &mut SettingsData {
        &mut self.data
    }
}

/// Reads the settings document for a data directory.
pub fn load(data: &DataDir) -> Result<SettingsSnapshot, SettingsError> {
    let loaded = state::load_settings(data)?;
    let locations = load_locations(data).map_err(SettingsError::Locations)?;
    Ok(SettingsSnapshot::from_state(
        loaded.data,
        loaded.origin,
        locations,
    ))
}

/// Resolves the paths the settings environment panel displays.
pub(crate) fn summarize(data: &DataDir) -> DataDirectorySummary {
    let game = data.game();
    DataDirectorySummary {
        root: data.identity().to_owned(),
        workspace: data.path(DataPath::Workspace).to_owned(),
        profiles: data.path(DataPath::Profiles).to_owned(),
        game_root: game.root().to_owned(),
        versions: game.versions().to_owned(),
        libraries: game.libraries().to_owned(),
        assets: game.assets().to_owned(),
        settings_file: data.document(Document::Settings),
    }
}
