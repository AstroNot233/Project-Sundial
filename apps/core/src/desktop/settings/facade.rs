// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop settings queries and commands.
//!
//! The frontend reads [`SettingsSnapshot`] values and sends every change
//! through [`SettingsClient`]. Core owns the pipeline; a command reserves
//! event capacity before the owner writes the document, then publishes the
//! committed snapshot.

use axlauncher_event::{EventEnvelope, EventOrigin, EventScope};
use axlauncher_network_spi::ServiceHost;
use axlauncher_scheduler_backend::Pipeline;
use axlauncher_storage::{DataDir, DataPath};

use super::super::events::DesktopEvents;
use super::configuration::{self, summarize};

use super::DataDirectorySummary;
use super::SettingsSnapshot;
use super::command::{
    SETTINGS_HANDLER, SettingsCommand, SettingsHandler, SettingsReply, SettingsRequest,
};
use super::finalize::SettingsFinalizer;
use axlauncher_state::SettingsError;

/// The settings command surface bound to one launcher data root.
#[derive(Clone)]
pub struct SettingsClient {
    scope: EventScope,
    pipeline: Pipeline<SettingsCommand, SettingsFinalizer>,
}

impl SettingsClient {
    pub(super) fn new(data: DataDir, events: &DesktopEvents) -> Self {
        let root = events.root_events(data.path(DataPath::Root));
        let scope = root.scope().event_scope();
        let finalizer = SettingsFinalizer {
            data,
            root,
            events: events.clone(),
        };
        let pipeline = events.command_pipeline(finalizer, SETTINGS_HANDLER, SettingsHandler);
        Self { scope, pipeline }
    }

    /// Reads the document for a data directory without publishing a commit.
    pub fn load(data: &DataDir) -> Result<SettingsSnapshot, SettingsError> {
        configuration::load(data)
    }

    pub fn data_directory_summary(data: &DataDir) -> DataDirectorySummary {
        summarize(data)
    }

    pub fn scope(&self) -> EventScope {
        self.scope
    }

    pub fn submit(&self, request: SettingsRequest) -> SettingsReply {
        self.pipeline.submit(EventEnvelope::new(
            self.scope,
            EventOrigin::User,
            SettingsCommand { request },
        ))
    }
}

/// The configured third-party sign-in proxy, or a direct connection.
pub fn fallen_proxy(settings: Option<&SettingsSnapshot>) -> Option<ServiceHost> {
    settings
        .filter(|settings| settings.service_sources().fallen_proxy())
        .map(|_| service_host("msp.fallenbreath.me"))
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
