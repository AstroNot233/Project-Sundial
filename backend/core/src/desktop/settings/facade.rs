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
use axlauncher_network_spi::ServiceHost;
use axlauncher_scheduler_backend::{Cancellation, Pipeline};
use axlauncher_storage::DataDir;

use super::super::events::DesktopEvents;
use super::configuration::{self, summarize};

use super::DataDirectorySummary;
use super::GlobalHeap;
use super::SettingsSnapshot;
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
    data: DataDir,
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
        let root = events.root_events(data.identity());
        let scope = root.scope().event_scope();
        let handler = SettingsHandler(data.clone());
        let finalizer = SettingsFinalizer {
            data: data.clone(),
            root,
            events: events.clone(),
        };
        let pipeline = events.command_pipeline(finalizer, SETTINGS_HANDLER, handler);
        Self {
            scope,
            data,
            pipeline,
        }
    }

    /// Reads the document for a data directory without publishing a commit.
    pub fn load(data: &DataDir) -> Result<SettingsSnapshot, SettingsError> {
        configuration::load(data)
    }

    pub fn data_directory_summary(data: &super::super::data::DataRoot) -> DataDirectorySummary {
        summarize(&data.0)
    }

    /// The data roots used when reloading settings or retrying startup.
    pub fn data_root(&self) -> super::super::data::DataRoot {
        self.data.clone().into()
    }

    pub fn can_select_workspace(&self) -> bool {
        self.data.mode() == axlauncher_storage::RunMode::Installed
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
#[path = "../../../../../tests/backend/core/src/desktop/settings/service.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/settings/sources.rs"]
mod source_tests;
