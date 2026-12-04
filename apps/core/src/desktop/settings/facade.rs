// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop settings queries and commands.
//!
//! The frontend reads [`SettingsSnapshot`] values and sends every change
//! through [`SettingsClient`]. Core owns the pipeline; a command reserves
//! event capacity before the owner writes the document, then publishes the
//! committed snapshot.

use axlauncher_domain::memory::MemoryAllocation;
use axlauncher_event::{EventEnvelope, EventOrigin, EventScope};
use axlauncher_network::{MirrorHosts, MirrorPreference, MirrorSettings, ReqwestNetwork};
use axlauncher_network_spi::{Network, ServiceHost};
use axlauncher_scheduler_backend::{Cancellation, Pipeline};
use axlauncher_storage::{DataDir, DataPath};

use super::super::downloads::{DownloadRoute, Downloads};
use super::super::events::DesktopEvents;
use super::configuration::{self, summarize};

use super::DataDirectorySummary;
use super::DownloadSource;
use super::GlobalHeap;
use super::SettingsSnapshot;
use super::SourcePreference;
use super::command::{
    SETTINGS_HANDLER, SettingsCommand, SettingsEdit, SettingsHandler, SettingsReply,
    SettingsRequest,
};
use super::finalize::SettingsFinalizer;
use axlauncher_state::SettingsError;

/// The settings command surface bound to one launcher data root.
#[derive(Clone)]
pub struct SettingsClient {
    scope: EventScope,
    pipeline: Pipeline<SettingsCommand, SettingsFinalizer>,
}

/// Cancels a heap edit only before the settings pipeline starts finalization.
pub struct SettingsCancellation(Cancellation);

impl SettingsCancellation {
    pub fn cancel(&self) {
        self.0.cancel();
    }
}

impl SettingsClient {
    pub(in crate::desktop) fn new(data: DataDir, events: &DesktopEvents) -> Self {
        let root = events.root_events(data.path(DataPath::Root));
        let scope = root.scope().event_scope();
        let handler = SettingsHandler(data.clone());
        let finalizer = SettingsFinalizer {
            data,
            root,
            events: events.clone(),
        };
        let pipeline = events.command_pipeline(finalizer, SETTINGS_HANDLER, handler);
        Self { scope, pipeline }
    }

    /// Reads the document for a data directory without publishing a commit.
    pub fn load(data: &DataDir) -> Result<SettingsSnapshot, SettingsError> {
        configuration::load(data)
    }

    pub fn data_directory_summary(data: &super::super::data::DataRoot) -> DataDirectorySummary {
        summarize(&data.0)
    }

    pub fn scope(&self) -> EventScope {
        self.scope
    }

    pub fn submit(&self, request: SettingsRequest) -> SettingsReply {
        self.pipeline.submit(EventEnvelope::new(
            self.scope,
            EventOrigin::User,
            SettingsCommand(SettingsEdit::Preferences(request)),
        ))
    }

    /// Validates and queues a heap edit against the value originally displayed.
    pub fn submit_global_heap(
        &self,
        expected: MemoryAllocation,
        choice: GlobalHeap,
    ) -> (SettingsReply, SettingsCancellation) {
        let cancellation = Cancellation::default();
        let reply = self.pipeline.submit_cancellable(
            EventEnvelope::new(
                self.scope,
                EventOrigin::User,
                SettingsCommand(SettingsEdit::GlobalHeap { expected, choice }),
            ),
            cancellation.clone(),
        );
        (reply, SettingsCancellation(cancellation))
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

    pub(in crate::desktop) fn mirrors(&self) -> MirrorSettings {
        self.mirrors.clone()
    }

    pub(in crate::desktop) fn network(&self) -> Result<impl Network + Clone + use<>, String> {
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
#[path = "../../../../../tests/apps/core/src/desktop/settings/service.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../../tests/apps/core/src/desktop/settings/sources.rs"]
mod source_tests;
