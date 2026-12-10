// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The desktop process's event context and lifecycle.

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::path::Path;
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicU64, Ordering},
};
use std::time::Duration;

use axlauncher_event::{
    Delivery, EventBus, EventEnvelope, EventMetadata, Reservation, TraceRecord,
};
use axlauncher_observability::{HookRegistry, Metrics};
use axlauncher_scheduler_backend::{BackendScheduler, Limits, Reply, SchedulerError};
use tokio::{
    runtime::Handle,
    sync::{Mutex as AsyncMutex, OwnedMutexGuard},
};
use uuid::Uuid;

use self::content::{ContentTasks, DirectoryHold, FOLDER_RELEASE_TIMEOUT};
use self::pipeline::command_pipeline;
use super::downloads::DownloadCenter;

mod completion;
pub mod content;
mod delivery;
mod launch_access;
mod lifecycle;
mod observability;
mod pipeline;
mod subscription;
mod workers;

pub use axlauncher_event::{EventId, EventOrigin, EventPayload, EventScope, ReserveError};
pub use completion::RequestCompletion;
pub(crate) use delivery::delivery_gap;
pub use delivery::fatal_delivery;
pub(super) use delivery::publish_reserved;
use delivery::publish_terminal;
pub use lifecycle::{
    DesktopEventStartupError, DesktopLifecycle, LifecycleEvent, Stage, StageStatus,
};
use observability::Instrumentation;
pub use observability::{DiagnosticKind, InstrumentationEvent};
pub use subscription::{EventView, ScopedSubscription, UiDelivery};
pub use workers::WorkerEvent;

/// An application-owned event context shared by desktop services.
#[derive(Clone)]
pub struct DesktopEvents {
    bus: EventBus,
    downloads: DownloadCenter,
    network_root: Arc<Mutex<Option<EventScope>>>,
    runtime: Handle,
    roots: Arc<Mutex<HashMap<EventRoot, Arc<RootEvents>>>>,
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
    state_version: AtomicU64,
    account_commit: Arc<AsyncMutex<()>>,
}

#[derive(PartialEq, Eq, Hash)]
enum EventRoot {
    Data(PathBuf),
    Profiles(PathBuf),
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

    pub(super) fn state_version(&self) -> Option<NonZeroU64> {
        NonZeroU64::new(self.state_version.load(Ordering::Acquire))
    }

    /// Advances the scope's version inside its serialized commit and publish sequence.
    pub(super) fn advance_state_version(&self) -> NonZeroU64 {
        let previous = self.state_version.fetch_add(1, Ordering::AcqRel);
        NonZeroU64::new(previous.wrapping_add(1)).unwrap_or_else(|| {
            axlauncher_observability::fatal("Desktop state version exhausted");
            std::process::abort();
        })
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
            downloads: DownloadCenter::new(bus.clone(), runtime),
            network_root: Arc::default(),
            bus,
            runtime: runtime.clone(),
            roots: Arc::default(),
            content: Arc::new(ContentTasks::new()),
            instrumentation,
        }
    }

    /// The shared runtime that drives desktop services.
    pub fn runtime(&self) -> crate::desktop::DesktopRuntime {
        crate::desktop::DesktopRuntime(self.runtime.clone())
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

    pub(super) fn query<Q, T, E, F>(
        &self,
        query: EventEnvelope<Q>,
        options: axlauncher_event::CallbackOptions,
        read: impl FnOnce(Q) -> F + Send + 'static,
    ) -> Reply<T, E>
    where
        Q: EventPayload + Clone,
        T: Send + 'static,
        E: From<SchedulerError> + Send + 'static,
        F: Future<Output = Result<T, E>> + Send,
    {
        self.commands.query(query, options, read)
    }

    /// Reserves, runs and settles a single blocking write inside its scope's lane.
    pub(super) fn commit<T, E, Terminal>(
        &self,
        cause: EventMetadata,
        write: impl FnOnce() -> Result<T, E> + Send + 'static,
        terminal: impl FnOnce(&Result<T, E>) -> Terminal + Send + 'static,
    ) -> Reply<T, E>
    where
        T: Send + 'static,
        E: From<SchedulerError> + Send + 'static,
        Terminal: EventPayload,
    {
        let events = self.clone();
        self.commands.commit(&cause, async move {
            let slot = events
                .try_reserve(cause.scope)
                .map_err(|error| match error {
                    ReserveError::Closed => SchedulerError::Closed,
                    ReserveError::TimedOut => SchedulerError::Busy,
                })?;
            let result = tokio::task::spawn_blocking(write)
                .await
                .unwrap_or_else(|_| Err(SchedulerError::Interrupted.into()));
            publish_terminal(slot, &cause, terminal(&result)).await;
            result
        })
    }

    pub(super) fn spawn_cleanup(&self, task: impl Future<Output = ()> + Send + 'static) {
        drop(self.runtime.spawn(task));
    }

    fn content_context(&self) -> (EventBus, Arc<ContentTasks>, DownloadCenter) {
        (
            self.bus.clone(),
            Arc::clone(&self.content),
            self.download_center(),
        )
    }

    pub(in crate::desktop) fn close_commands(&self) {
        self.commands.close();
    }

    pub(in crate::desktop) async fn drain_commands(&self) {
        self.commands.drained().await;
    }

    pub fn download_center(&self) -> DownloadCenter {
        self.downloads.clone()
    }

    pub(super) fn activate_network_settings(
        &self,
        root: &RootEvents,
        version: Option<NonZeroU64>,
        apply: impl FnOnce(),
    ) -> bool {
        let mut active = self
            .network_root
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if version < root.state_version() {
            return false;
        }
        apply();
        *active = Some(root.scope().event_scope());
        true
    }

    pub(super) fn apply_network_commit(&self, scope: EventScope, apply: impl FnOnce()) {
        let active = self
            .network_root
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active.is_none_or(|active| active == scope) {
            apply();
        }
    }

    pub(super) fn begin_download(
        &self,
        kind: super::downloads::DownloadTaskKind,
        label: &str,
        stages: &[super::downloads::StageKind],
    ) -> Result<super::downloads::TaskOwner, super::downloads::DownloadsClosed> {
        self.downloads.begin(kind, label, stages)
    }

    fn close_downloads(&self) {
        self.downloads.close();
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
        self.events_for_root(EventRoot::Data(path.to_path_buf()))
    }

    pub(super) fn profile_events(&self, path: &Path) -> Arc<RootEvents> {
        self.events_for_root(EventRoot::Profiles(path.to_path_buf()))
    }

    fn events_for_root(&self, root: EventRoot) -> Arc<RootEvents> {
        let mut roots = self.roots.lock().expect("desktop event roots");
        Arc::clone(roots.entry(root).or_insert_with(|| {
            Arc::new(RootEvents {
                scope: RootScope(Uuid::new_v4()),
                instance_commit: Mutex::new(()),
                state_version: AtomicU64::new(0),
                account_commit: Arc::default(),
            })
        }))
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

#[cfg(test)]
#[path = "../../../../tests/backend/core/src/desktop/events/publish.rs"]
mod publish_tests;
