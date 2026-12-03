// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The desktop process's event context and lifecycle.

use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicU64, Ordering},
};
use std::time::Duration;

use axlauncher_event::{
    CallbackObserver, Delivery, EventBus, EventEnvelope, EventId, EventMetadata, EventOrigin,
    EventPayload, EventScope, Registration, RegistrationError, Reservation, ReserveError,
    ScopedRegistration, TraceRecord,
};
use axlauncher_observability::{HookRegistry, Metrics};
use axlauncher_scheduler_backend::{BackendScheduler, Limits};
use tokio::{
    runtime::Handle,
    sync::{Mutex as AsyncMutex, OwnedMutexGuard},
};
use uuid::Uuid;

use self::content::{ContentTasks, DesktopContent, DirectoryHold, FOLDER_RELEASE_TIMEOUT};
use self::pipeline::command_pipeline;
use axlauncher_storage::DataDir;

pub mod content;
mod lifecycle;
mod observability;
mod pipeline;
mod workers;

pub use lifecycle::{
    DesktopEventStartupError, DesktopLifecycle, LifecycleEvent, Stage, StageStatus,
};
use observability::Instrumentation;
pub use observability::{DiagnosticKind, InstrumentationEvent};
pub use workers::WorkerEvent;

/// An application-owned event context shared by desktop services.
#[derive(Clone)]
pub struct DesktopEvents {
    bus: EventBus,
    runtime: Handle,
    roots: Arc<Mutex<HashMap<PathBuf, Arc<RootEvents>>>>,
    content: Arc<ContentTasks>,
    instrumentation: Arc<Instrumentation>,
    commands: BackendScheduler,
}

/// Opaque identity of a managed root for the lifetime of a desktop session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RootScope(Uuid);

impl RootScope {
    pub const fn event_scope(self) -> EventScope {
        EventScope::Root(self.0)
    }
}

pub(super) struct RootEvents {
    scope: RootScope,
    instance_commit: Mutex<()>,
    instance_revision: AtomicU64,
    settings_revision: AtomicU64,
    account_commit: Arc<AsyncMutex<()>>,
}

impl RootEvents {
    pub(super) fn scope(&self) -> RootScope {
        self.scope
    }

    pub(super) fn order_instance_commits(&self) -> MutexGuard<'_, ()> {
        self.instance_commit
            .lock()
            .expect("desktop instance commits")
    }

    pub(super) fn instance_revision(&self) -> u64 {
        self.instance_revision.load(Ordering::Acquire)
    }

    pub(super) fn next_instance_revision(&self) -> u64 {
        self.instance_revision.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub(super) fn next_settings_revision(&self) -> u64 {
        self.settings_revision.fetch_add(1, Ordering::AcqRel) + 1
    }
}

const ADMISSION_TIMEOUT: Duration = Duration::from_secs(5);

impl DesktopEvents {
    #[cfg(test)]
    pub(crate) fn with_bus(bus: EventBus, runtime: &Handle) -> Self {
        let (signals, _receiver) = tokio::sync::mpsc::channel(1);
        Self::with_instrumentation(
            bus,
            runtime,
            Instrumentation::new(Metrics::default(), signals),
        )
    }

    pub(in crate::desktop::events) fn with_instrumentation(
        bus: EventBus,
        runtime: &Handle,
        instrumentation: Arc<Instrumentation>,
    ) -> Self {
        Self {
            commands: BackendScheduler::new(runtime.clone(), Limits::default()),
            bus,
            runtime: runtime.clone(),
            roots: Arc::default(),
            content: Arc::new(ContentTasks::new()),
            instrumentation,
        }
    }

    pub(in crate::desktop) fn command_pipeline<C, F>(
        &self,
        finalizer: F,
        options: axlauncher_event::CallbackOptions,
        handler: impl axlauncher_scheduler_backend::Handler<C>,
    ) -> axlauncher_scheduler_backend::Pipeline<C, F>
    where
        C: axlauncher_scheduler_backend::Command,
        F: axlauncher_scheduler_backend::Finalizer<C>,
    {
        command_pipeline(&self.commands, finalizer, options, handler)
    }

    pub(in crate::desktop) fn close_commands(&self) {
        self.commands.close();
    }

    pub(in crate::desktop) async fn drain_commands(&self) {
        self.commands.drained().await;
    }

    pub(super) fn content_service(&self, data: DataDir) -> DesktopContent {
        DesktopContent::bind(data, self.bus.clone(), Arc::clone(&self.content))
    }

    fn close_content(&self) {
        self.content.close();
    }

    pub(super) fn release_content(&self, directory: &Path) -> std::io::Result<DirectoryHold> {
        self.content.release(directory, FOLDER_RELEASE_TIMEOUT)
    }

    pub(super) fn reserve_launch(
        &self,
        directory: &Path,
    ) -> Result<(Reservation, DirectoryHold), ReserveError> {
        let terminal = self.try_reserve(EventScope::System)?;
        Ok((terminal, self.content.hold_running(directory)?))
    }

    #[cfg(test)]
    pub(super) fn content_tasks(&self) -> &Arc<ContentTasks> {
        &self.content
    }

    pub(super) fn root_events(&self, path: &Path) -> Arc<RootEvents> {
        let mut roots = self.roots.lock().expect("desktop event roots");
        Arc::clone(roots.entry(path.to_path_buf()).or_insert_with(|| {
            Arc::new(RootEvents {
                scope: RootScope(Uuid::new_v4()),
                instance_commit: Mutex::new(()),
                instance_revision: AtomicU64::new(0),
                settings_revision: AtomicU64::new(0),
                account_commit: Arc::default(),
            })
        }))
    }

    /// A registration belongs to one exact scope.
    pub fn register(
        &self,
        scope: EventScope,
        registration: Registration,
    ) -> Result<ScopedRegistration, RegistrationError> {
        self.bus.register(scope, self.instrument(registration))
    }

    /// A callback for one reserved event in the shared system scope.
    pub fn register_event(
        &self,
        event: EventId,
        registration: Registration,
    ) -> Result<ScopedRegistration, RegistrationError> {
        self.bus
            .register_event(EventScope::System, event, self.instrument(registration))
    }

    pub fn metrics(&self) -> Metrics {
        self.instrumentation.metrics()
    }

    pub fn hooks(&self) -> HookRegistry {
        self.instrumentation.hooks()
    }

    /// A snapshot of the current bounded dispatch diagnostics.
    pub fn trace(&self) -> Vec<TraceRecord> {
        self.bus.trace()
    }

    pub(super) fn publish<E: EventPayload>(&self, event: EventEnvelope<E>) -> Option<Delivery> {
        self.bus.try_publish(event).ok()
    }

    pub(super) fn reserve(&self, scope: EventScope) -> Result<Reservation, ReserveError> {
        self.bus.reserve(scope, ADMISSION_TIMEOUT)
    }

    pub(super) fn reserve_pair(&self, scope: EventScope) -> Result<[Reservation; 2], ReserveError> {
        self.bus.reserve_pair(scope, ADMISSION_TIMEOUT)
    }

    pub(super) fn try_reserve(&self, scope: EventScope) -> Result<Reservation, ReserveError> {
        self.bus.reserve(scope, Duration::ZERO)
    }

    pub(super) fn try_reserve_pair(
        &self,
        scope: EventScope,
    ) -> Result<[Reservation; 2], ReserveError> {
        self.bus.reserve_pair(scope, Duration::ZERO)
    }

    fn instrument(&self, registration: Registration) -> Registration {
        let observer: Arc<dyn CallbackObserver> = self.instrumentation.clone();
        registration.with_observer(observer)
    }

    pub(super) async fn order_account_commits(
        &self,
        root: &RootEvents,
    ) -> Result<OwnedMutexGuard<()>, ReserveError> {
        let waiting = {
            let _runtime = self.runtime.enter();
            tokio::time::timeout(
                ADMISSION_TIMEOUT,
                Arc::clone(&root.account_commit).lock_owned(),
            )
        };
        waiting.await.map_err(|_| ReserveError::TimedOut)
    }
}

/// The reserved terminal event for a desktop request with a private result.
pub struct RequestCompletion<E> {
    slot: Reservation,
    settled: E,
}

impl<E: EventPayload> RequestCompletion<E> {
    pub(super) fn reserve(events: &DesktopEvents, settled: E) -> Result<Self, ReserveError> {
        Ok(Self {
            slot: events.try_reserve(EventScope::System)?,
            settled,
        })
    }

    pub fn id(&self) -> EventId {
        self.slot.id()
    }

    pub async fn run<T>(self, request: impl Future<Output = T>) -> T {
        let result = request.await;
        let notice = self.slot.envelope(EventOrigin::System, self.settled, None);
        publish_reserved(self.slot, notice);
        result
    }
}

pub(super) fn publish_reserved<E: EventPayload>(
    reservation: Reservation,
    event: EventEnvelope<E>,
) -> Delivery {
    let metadata = *event.metadata();
    reservation
        .publish(event, interrupted)
        .unwrap_or_else(|error| {
            fatal_delivery(&metadata, &error.to_string());
        })
}

fn interrupted(metadata: &EventMetadata) {
    fatal_delivery(metadata, "dispatch was interrupted after commit");
}

/// A live view cannot continue when a committed state was missed.
pub fn fatal_delivery(metadata: &EventMetadata, reason: &str) -> ! {
    axlauncher_observability::fatal(&format!(
        "Fatal desktop event delivery failure for {} ({:?}): {reason}",
        metadata.kind.payload_type, metadata.id
    ));
    std::process::abort()
}
