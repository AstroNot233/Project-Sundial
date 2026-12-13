use std::num::NonZeroU16;
use std::path::PathBuf;
use std::time::Duration;

use axlauncher_event::{
    CallbackOptions, EventCategory, EventEnvelope, EventOrigin, EventPayload, EventScope,
    LifecyclePhase,
};
use axlauncher_scheduler_backend::{Pipeline, Reply, SchedulerError};
use uuid::Uuid;

use super::command::{ModpackCommand, ModpackHandler};
use super::finalize::ModpackFinalizer;
use super::suspended::Suspended;
use super::{
    ModpackCancellation, ModpackInspectError, ModpackInspectView, ModpackInstallError,
    ModpackInstallResult, ModpackRequest, blocking,
};
use crate::desktop::content::ContentClient;
use crate::desktop::events::DesktopEvents;

pub type ModpackInspectReply = Reply<ModpackInspectView, ModpackInspectError>;
pub type ModpackInstallReply = Reply<ModpackInstallResult, ModpackInstallError>;

const INSTALL_HANDLER: CallbackOptions =
    CallbackOptions::new("modpack-install", 0, Duration::from_hours(24));
const INSPECT_QUERY: CallbackOptions =
    CallbackOptions::new("modpack-inspect", 0, Duration::from_secs(30));

/// The modpack commands and queries installed by desktop bootstrap.
#[derive(Clone)]
pub struct ModpackClient {
    events: DesktopEvents,
    pipeline: Pipeline<ModpackCommand, ModpackFinalizer>,
}

impl ModpackClient {
    /// A catalog version can be installed when its pack archive has a verification digest.
    pub fn can_install_version(
        provider: crate::desktop::content_catalog::Provider,
        version: &crate::desktop::content_catalog::VersionSummary,
    ) -> bool {
        super::catalog::has_archive(provider, version)
    }

    pub(crate) fn new(events: &DesktopEvents) -> Self {
        let suspended = Suspended::default();
        let pipeline = events.command_pipeline(
            ModpackFinalizer::new(events.clone(), suspended.clone()),
            INSTALL_HANDLER,
            ModpackHandler::new(
                suspended,
                events.download_center(),
                ContentClient::new(events),
            ),
        );
        Self {
            events: events.clone(),
            pipeline,
        }
    }

    pub(super) fn events(&self) -> &DesktopEvents {
        &self.events
    }

    /// Reads a selected archive without touching the data directory.
    pub fn inspect(&self, path: PathBuf) -> ModpackInspectReply {
        let query = EventEnvelope::new(
            EventScope::Installation(Uuid::new_v4()),
            EventOrigin::User,
            Inspect(path),
        );
        self.events.query(query, INSPECT_QUERY, |query| async move {
            blocking(move || super::identify::inspect(query.0))
                .await?
                .map_err(|error| ModpackInspectError(error.to_string()))
        })
    }

    /// Submits an install or resume after the caller binds its progress scope.
    pub fn submit(
        &self,
        request: ModpackRequest,
        cancellation: &mut ModpackCancellation,
    ) -> ModpackInstallReply {
        if std::mem::replace(&mut cancellation.submitted, true) {
            return Reply::ready(Err(SchedulerError::Duplicate.into()));
        }
        self.pipeline.submit_cancellable(
            EventEnvelope::new(
                cancellation.scope(),
                EventOrigin::User,
                ModpackCommand(request),
            ),
            cancellation.signal.clone(),
        )
    }

    /// The installed release determines the least stable channel this query considers.
    pub fn check_update(
        &self,
        data: crate::desktop::data::DataRoot,
        source: crate::desktop::content::ContentInstance,
    ) -> Reply<Option<super::PackUpdate>, ModpackInstallError> {
        super::updates::check(&self.events, data, source)
    }

    /// Identifies instances supported by the in-place modpack updater.
    pub fn can_check_update(instance: &crate::desktop::instance_model::Instance) -> bool {
        if let Some(profile) = instance.profile() {
            return super::upgrade::linked_profile(profile).is_ok();
        }
        instance.pack_link().is_some() && instance.game().and_then(|game| game.base()).is_some()
    }
}

#[derive(Clone)]
struct Inspect(PathBuf);

impl EventPayload for Inspect {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/modpacks/facade.rs"]
mod tests;
