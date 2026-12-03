// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop settings queries and commands.
//!
//! The frontend reads [`SettingsSnapshot`] values and sends every change
//! through [`DesktopSettings`]. A command reserves event capacity before the
//! owner writes the document, then publishes the committed snapshot.

use std::fmt;
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;

use axlauncher_domain::normalize_game_language;
use axlauncher_event::{
    EventCategory, EventOrigin, EventPayload, EventScope, LifecyclePhase, Reservation, ReserveError,
};
use axlauncher_network::{MirrorHosts, MirrorPreference, MirrorSettings, ReqwestNetwork};
use axlauncher_network_spi::{Network, ServiceHost};
use axlauncher_state::{
    self as state, SettingsChange, SettingsData, SettingsError, SettingsOrigin,
};
use axlauncher_storage::{DataDir, DataPath};

use super::configuration::summarize;
use super::downloads::{DownloadRoute, Downloads};
use super::events::{DesktopEvents, RootEvents, RootScope, publish_reserved};

pub use super::configuration::{
    DataDirectorySummary, ServiceSourceOptions, SettingsOriginView, SettingsSnapshot,
};
pub use axlauncher_state::{
    DownloadSource, LauncherLanguage, SETTINGS_SCHEMA_VERSION, SourcePreference, ThemeChoice,
};

/// The kind of change carried by a committed settings event.
#[derive(Debug, Clone)]
pub enum SettingsChangeView {
    Theme(ThemeChoice),
    LauncherLanguage(LauncherLanguage),
    DefaultGameLanguage(String),
    DownloadConcurrency(NonZeroU32),
    DownloadSource(DownloadSource, SourcePreference),
    FallenProxy(bool),
    Environment {
        theme: Option<ThemeChoice>,
        default_game_language: Option<String>,
    },
}

/// A settings document write that was committed and published.
#[derive(Debug, Clone)]
pub struct SettingsCommitted {
    data_root: RootScope,
    revision: u64,
    change: SettingsChangeView,
    snapshot: SettingsSnapshot,
}

impl SettingsCommitted {
    pub const fn data_root(&self) -> RootScope {
        self.data_root
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn change(&self) -> &SettingsChangeView {
        &self.change
    }

    pub fn snapshot(&self) -> &SettingsSnapshot {
        &self.snapshot
    }
}

impl EventPayload for SettingsCommitted {
    const CATEGORY: EventCategory = EventCategory::System;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

/// A settings command that did not commit.
#[derive(Debug)]
pub enum SettingsCommandError {
    Admission(ReserveError),
    Settings(SettingsError),
    InvalidGameLanguage,
}

impl fmt::Display for SettingsCommandError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Admission(error) => {
                write!(formatter, "The settings change was not admitted: {error}")
            }
            Self::Settings(error) => error.fmt(formatter),
            Self::InvalidGameLanguage => {
                formatter.write_str("The game language is not a valid locale code.")
            }
        }
    }
}

impl std::error::Error for SettingsCommandError {}

impl From<ReserveError> for SettingsCommandError {
    fn from(error: ReserveError) -> Self {
        Self::Admission(error)
    }
}

impl From<SettingsError> for SettingsCommandError {
    fn from(error: SettingsError) -> Self {
        Self::Settings(error)
    }
}

/// Binds settings queries and commands to one data directory snapshot.
#[derive(Clone)]
pub struct DesktopSettings {
    data: DataDir,
    events: DesktopEvents,
    root: Arc<RootEvents>,
}

impl DesktopSettings {
    pub fn new(data: DataDir, events: &DesktopEvents) -> Self {
        Self {
            root: events.root_events(data.path(DataPath::Root)),
            data,
            events: events.clone(),
        }
    }

    /// Reads the document for a data directory without publishing a commit.
    pub fn load(data: &DataDir) -> Result<SettingsSnapshot, SettingsError> {
        super::configuration::load(data)
    }

    pub fn scope(&self) -> EventScope {
        self.root.scope().event_scope()
    }

    /// The resolved paths for this directory snapshot.
    pub fn data_directory_summary(&self) -> DataDirectorySummary {
        summarize(&self.data)
    }

    pub fn set_theme(&self, theme: ThemeChoice) -> Result<SettingsSnapshot, SettingsCommandError> {
        self.commit(SettingsChangeView::Theme(theme), move |data| {
            data.apply_change(SettingsChange::Theme(theme));
        })
    }

    pub fn set_launcher_language(
        &self,
        language: LauncherLanguage,
    ) -> Result<SettingsSnapshot, SettingsCommandError> {
        self.commit(
            SettingsChangeView::LauncherLanguage(language),
            move |data| {
                data.set_launcher_language(language);
            },
        )
    }

    pub fn set_default_game_language(
        &self,
        language: &str,
    ) -> Result<SettingsSnapshot, SettingsCommandError> {
        let language =
            normalize_game_language(language).ok_or(SettingsCommandError::InvalidGameLanguage)?;
        self.commit(
            SettingsChangeView::DefaultGameLanguage(language.clone()),
            move |data| data.apply_change(SettingsChange::DefaultGameLanguage(language)),
        )
    }

    pub fn set_download_concurrency(
        &self,
        maximum: NonZeroU32,
    ) -> Result<SettingsSnapshot, SettingsCommandError> {
        self.commit(
            SettingsChangeView::DownloadConcurrency(maximum),
            move |data| data.apply_change(SettingsChange::DownloadConcurrency(maximum.get())),
        )
    }

    pub fn set_download_source(
        &self,
        source: DownloadSource,
        preference: SourcePreference,
    ) -> Result<SettingsSnapshot, SettingsCommandError> {
        self.commit(
            SettingsChangeView::DownloadSource(source, preference),
            move |data| data.apply_change(SettingsChange::DownloadSource(source, preference)),
        )
    }

    pub fn set_fallen_proxy(
        &self,
        enabled: bool,
    ) -> Result<SettingsSnapshot, SettingsCommandError> {
        self.commit(SettingsChangeView::FallenProxy(enabled), move |data| {
            data.apply_change(SettingsChange::FallenProxy(enabled));
        })
    }

    /// Saves the environment panel's theme and game language in one commit.
    pub fn save_environment(
        &self,
        theme: Option<ThemeChoice>,
        game_language: Option<String>,
    ) -> Result<SettingsSnapshot, SettingsCommandError> {
        let language = game_language
            .map(|raw| {
                normalize_game_language(&raw).ok_or(SettingsCommandError::InvalidGameLanguage)
            })
            .transpose()?;
        if theme.is_none() && language.is_none() {
            return Self::load(&self.data).map_err(SettingsCommandError::Settings);
        }
        let change = SettingsChangeView::Environment {
            theme,
            default_game_language: language.clone(),
        };
        self.commit(change, move |data| apply_environment(data, theme, language))
    }

    fn commit(
        &self,
        change: SettingsChangeView,
        update: impl FnOnce(&mut SettingsData),
    ) -> Result<SettingsSnapshot, SettingsCommandError> {
        let slot = self.reserve()?;
        let _order = self.root.order_settings_commits();
        let state::SettingsWrite { data, changed } =
            state::update_settings(self.data.path(DataPath::Root), update)?;
        let snapshot = SettingsSnapshot::from_state(data, SettingsOrigin::Stored);
        if !changed {
            drop(slot);
            return Ok(snapshot);
        }
        let event = slot.envelope(
            EventOrigin::User,
            SettingsCommitted {
                data_root: self.root.scope(),
                revision: self.root.next_settings_revision(),
                change,
                snapshot: snapshot.clone(),
            },
            None,
        );
        publish_reserved(slot, event);
        Ok(snapshot)
    }

    fn reserve(&self) -> Result<Reservation, SettingsCommandError> {
        self.events
            .try_reserve(self.scope())
            .map_err(SettingsCommandError::Admission)
    }
}

fn apply_environment(
    data: &mut SettingsData,
    theme: Option<ThemeChoice>,
    language: Option<String>,
) {
    if let Some(theme) = theme {
        data.apply_change(SettingsChange::Theme(theme));
    }
    if let Some(language) = language {
        data.apply_change(SettingsChange::DefaultGameLanguage(language));
    }
}

/// Download concurrency and provider configuration derived from settings.
#[derive(Clone)]
pub struct DownloadOptions {
    concurrency: usize,
    mirrors: MirrorSettings,
}

impl DownloadOptions {
    pub fn from_snapshot(settings: Option<&SettingsSnapshot>) -> Self {
        let mut mirrors = MirrorSettings {
            hosts: MirrorHosts {
                bmclapi: Some(service_host("bmclapi2.bangbang93.com")),
                mcim: Some(service_host("mod.mcimirror.top")),
                aliyun: Some(service_host("maven.aliyun.com")),
            },
            ..MirrorSettings::default()
        };
        let concurrency = settings.map_or(0, |settings| {
            let sources = settings.service_sources();
            mirrors.metadata =
                mirror_preference(sources.preference(DownloadSource::MinecraftMetadata));
            mirrors.files = mirror_preference(sources.preference(DownloadSource::MinecraftFiles));
            mirrors.maven_central =
                mirror_preference(sources.preference(DownloadSource::MavenCentral));
            settings.max_concurrent_downloads() as usize
        });
        Self {
            concurrency,
            mirrors,
        }
    }

    pub fn concurrency(&self) -> usize {
        self.concurrency
    }

    pub(super) fn mirrors(&self) -> MirrorSettings {
        self.mirrors.clone()
    }

    pub(super) fn network(&self) -> Result<impl Network + Clone + use<>, String> {
        ReqwestNetwork::desktop_with_mirrors(self.mirrors.clone())
            .map_err(|error| error.to_string())
    }

    pub fn downloader(&self, data: &DataDir) -> Downloads {
        Downloads::new(data.clone(), DownloadRoute::Mirrors(self.mirrors.clone()))
    }
}

/// The configured third-party sign-in proxy, or a direct connection.
pub fn fallen_proxy(settings: Option<&SettingsSnapshot>) -> Option<ServiceHost> {
    settings
        .filter(|settings| settings.service_sources().fallen_proxy())
        .map(|_| service_host("msp.fallenbreath.me"))
}

fn mirror_preference(preference: SourcePreference) -> MirrorPreference {
    match preference {
        SourcePreference::Auto => MirrorPreference::Auto,
        SourcePreference::OfficialOnly => MirrorPreference::OfficialOnly,
        SourcePreference::MirrorPreferred => MirrorPreference::MirrorPreferred,
    }
}

fn service_host(host: &str) -> ServiceHost {
    ServiceHost::parse(host).expect("a built-in service hostname")
}

#[cfg(test)]
#[path = "../../../../tests/apps/core/src/desktop/settings.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../tests/apps/core/src/desktop/settings/sources.rs"]
mod source_tests;
