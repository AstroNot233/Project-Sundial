// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashSet;
use std::fmt;
use std::num::NonZeroU16;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use axlauncher_event::{
    BusConfig, BusObserver, Diagnostics, EventBus, EventCategory, EventEnvelope, EventOrigin,
    EventPayload, EventScope, LifecyclePhase,
};
use axlauncher_observability::{Metrics, metric};
use axlauncher_spi::{Event, Telemetry};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::mpsc;

use super::observability::{DiagnosticSignal, Instrumentation};
use super::{DesktopEvents, InstrumentationEvent, workers};
use crate::WorkerImages;

struct LoggingTelemetry;

impl Telemetry for LoggingTelemetry {
    fn record(&self, event: Event) {
        tracing::info!(target: "axlauncher::telemetry", event = %event.name, "telemetry");
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Boot,
    Config,
    Secrets,
    Storage,
    Identity,
    Accounts,
    ContentProviders,
    Ready,
    Shutdown,
}

impl Stage {
    const fn next(self) -> Option<Self> {
        Some(match self {
            Self::Boot => Self::Config,
            Self::Config => Self::Secrets,
            Self::Secrets => Self::Storage,
            Self::Storage => Self::Identity,
            Self::Identity => Self::Accounts,
            Self::Accounts => Self::ContentProviders,
            Self::ContentProviders => Self::Ready,
            Self::Ready => Self::Shutdown,
            Self::Shutdown => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageStatus {
    Ready,
    Deferred,
    Partial,
    Failed,
    Unavailable,
    Closing,
}

/// Observes a desktop stage. Pre-hook decisions apply to its dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LifecycleEvent {
    pub stage: Stage,
    pub status: StageStatus,
}

impl EventPayload for LifecycleEvent {
    const CATEGORY: EventCategory = EventCategory::System;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopEventStartupError {
    Runtime,
}

impl fmt::Display for DesktopEventStartupError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("could not start the desktop event callback executor")
    }
}

impl std::error::Error for DesktopEventStartupError {}

/// Owns one desktop application's bus and its callback executor.
pub struct DesktopLifecycle {
    dispatch: Option<Dispatch>,
    events: DesktopEvents,
    worker_events: std::sync::Arc<workers::WorkerEvents>,
    next: Option<Stage>,
}

impl DesktopLifecycle {
    /// Starts dispatch and observes the desktop bootstrap.
    pub fn start() -> Result<Self, DesktopEventStartupError> {
        let mut lifecycle = Self::new()?;
        lifecycle.observe(Stage::Boot, StageStatus::Ready);
        Ok(lifecycle)
    }

    fn new() -> Result<Self, DesktopEventStartupError> {
        Self::with_dispatch(Dispatch::start())
    }

    fn with_dispatch(
        dispatch: Result<(Dispatch, DesktopEvents), DesktopEventStartupError>,
    ) -> Result<Self, DesktopEventStartupError> {
        let (dispatch, events) = dispatch?;
        let worker_events = workers::WorkerEvents::install(events.clone());
        Ok(Self {
            events,
            dispatch: Some(dispatch),
            worker_events,
            next: Some(Stage::Boot),
        })
    }

    pub fn events(&self) -> DesktopEvents {
        self.events.clone()
    }

    /// Observes each startup stage once in bootstrap order.
    pub fn observe(&mut self, stage: Stage, status: StageStatus) {
        if stage == Stage::Shutdown || self.next != Some(stage) {
            return;
        }
        self.next = stage.next();
        let _span =
            tracing::info_span!("desktop.lifecycle", stage = ?stage, status = ?status).entered();
        self.events()
            .metrics()
            .counter(metric::DESKTOP_LIFECYCLE)
            .inc();
        tracing::info!("desktop stage observed");
        self.events().publish(notification(stage, status));
    }

    /// Closes admission and stops workers while final reserved events can still drain.
    pub fn begin_shutdown(&mut self) -> Option<JoinHandle<()>> {
        self.shutdown_with(
            |_| {},
            WorkerImages::begin_shutdown,
            |workers| workers.reap(),
        )
    }

    fn shutdown_with<T: Send + 'static>(
        &mut self,
        after_flush: impl FnOnce(&EventBus) + Send + 'static,
        begin_workers: impl FnOnce() -> T,
        reap_workers: impl FnOnce(T) + Send + 'static,
    ) -> Option<JoinHandle<()>> {
        self.next.take()?;
        self.events()
            .metrics()
            .counter(metric::DESKTOP_SHUTDOWN)
            .inc();
        tracing::info!("desktop shutdown requested");
        self.events.close_commands();
        self.worker_events.close();
        self.events.close_downloads();
        self.events.close_content();
        let dispatch = self.dispatch.take().expect("active desktop event runtime");
        let workers = begin_workers();
        Some(thread::spawn(move || {
            dispatch.drain(after_flush);
            reap_workers(workers);
        }))
    }
}

impl Drop for DesktopLifecycle {
    fn drop(&mut self) {
        self.events.close_commands();
        self.worker_events.close();
        self.events.close_downloads();
        self.events.close_content();
        let Some(dispatch) = self.dispatch.take() else {
            return;
        };
        thread::spawn(move || dispatch.drain(|_| {}))
            .join()
            .expect("finish desktop event dispatch");
    }
}

struct Dispatch {
    runtime: Runtime,
    bus: EventBus,
    events: DesktopEvents,
    reporter: tokio::task::JoinHandle<()>,
}

impl Dispatch {
    fn start() -> Result<(Self, DesktopEvents), DesktopEventStartupError> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("axlauncher-events")
            .enable_all()
            .build()
            .map_err(|_| DesktopEventStartupError::Runtime)?;
        let metrics = Metrics::global();
        let (signals, signals_rx) = mpsc::channel(64);
        let instrumentation = Instrumentation::new(metrics, signals);
        let (bus, diagnostics) = {
            let _runtime = runtime.enter();
            let observer: Arc<dyn BusObserver> = instrumentation.clone();
            EventBus::with_diagnostics_and_observer(BusConfig::default(), Some(observer))
                .map_err(|_| DesktopEventStartupError::Runtime)?
        };
        let events =
            DesktopEvents::with_instrumentation(bus.clone(), runtime.handle(), instrumentation);
        let reporter = runtime.spawn(report_diagnostics(diagnostics));
        drop(runtime.spawn(report_instrumentation(signals_rx, events.clone())));
        Ok((
            Self {
                runtime,
                bus,
                events: events.clone(),
                reporter,
            },
            events,
        ))
    }

    fn close(&self) {
        let shutdown = notification(Stage::Shutdown, StageStatus::Closing);
        let _ = self.bus.close_with(shutdown);
    }

    fn drain(self, after_flush: impl FnOnce(&EventBus)) {
        self.runtime.block_on(async {
            self.events.drain_commands().await;
            self.close();
            self.bus.shutdown().await;
        });
        let _ = self.runtime.block_on(self.reporter);
        after_flush(&self.bus);
    }
}

fn notification(stage: Stage, status: StageStatus) -> EventEnvelope<LifecycleEvent> {
    EventEnvelope::new(
        EventScope::System,
        EventOrigin::System,
        LifecycleEvent { stage, status },
    )
}

async fn report_diagnostics(mut diagnostics: Diagnostics) {
    while let Some(record) = diagnostics.recv().await {
        let _ = tokio::task::spawn_blocking(move || {
            LoggingTelemetry.record(Event {
                name: format!(
                    "Event dispatch {}: {:?}",
                    record.event.kind.payload_type, record.outcome
                ),
            });
        })
        .await;
    }
    let missed = diagnostics.missed();
    if missed != 0 {
        Metrics::global()
            .counter(metric::DIAGNOSTICS_DROPPED)
            .add(missed as u64);
        tracing::warn!(missed, "event diagnostics queue omitted failure records");
        LoggingTelemetry.record(Event {
            name: format!("Event diagnostics queue omitted {missed} failure records"),
        });
    }
}

async fn report_instrumentation(
    mut signals: mpsc::Receiver<DiagnosticSignal>,
    events: DesktopEvents,
) {
    let mut reported = HashSet::new();
    while let Some(signal) = signals.recv().await {
        if !reported.insert((signal.kind, signal.subject)) {
            continue;
        }
        let event = EventEnvelope::new(
            EventScope::System,
            EventOrigin::System,
            InstrumentationEvent {
                kind: signal.kind,
                subject: signal.subject,
                count: signal.count,
            },
        );
        let _ = events.publish(event);
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/src/desktop/events/lifecycle.rs"]
mod tests;
