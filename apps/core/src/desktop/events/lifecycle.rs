// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU16;
use std::thread::{self, JoinHandle};

use axlauncher_event::{
    BusConfig, EventBus, EventCategory, EventEnvelope, EventOrigin, EventPayload, EventScope,
    LifecyclePhase, TraceOutcome, TraceRecord,
};
use axlauncher_spi::{Event, Telemetry};
use axlauncher_telemetry::LoggingTelemetry;
use tokio::runtime::{Builder, Runtime};

use super::DesktopEvents;
use crate::WorkerImages;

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
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

#[derive(Debug, Clone, Copy)]
enum DispatchStartError {
    Runtime,
    Inventory,
}

impl DispatchStartError {
    const fn message(self) -> &'static str {
        match self {
            Self::Runtime => "could not start the callback executor",
            Self::Inventory => "event callback inventory rejected",
        }
    }
}

/// Owns one desktop application's bus and its callback executor.
pub struct DesktopLifecycle {
    dispatch: Option<(Runtime, EventBus)>,
    next: Option<Stage>,
}

impl DesktopLifecycle {
    /// Starts dispatch and observes the desktop bootstrap.
    pub fn start() -> Self {
        let mut lifecycle = Self::new();
        lifecycle.observe(Stage::Boot, StageStatus::Ready);
        lifecycle
    }

    fn new() -> Self {
        let dispatch = match start_dispatch() {
            Ok(dispatch) => Some(dispatch),
            Err(reason) => {
                LoggingTelemetry.record(Event {
                    name: format!("Desktop event dispatch unavailable: {}", reason.message()),
                });
                None
            }
        };
        Self {
            dispatch,
            next: Some(Stage::Boot),
        }
    }

    pub fn events(&self) -> DesktopEvents {
        self.dispatch
            .as_ref()
            .map_or_else(DesktopEvents::default, |(_, bus)| {
                DesktopEvents::with_bus(bus.clone())
            })
    }

    /// Observes each startup stage once in bootstrap order.
    pub fn observe(&mut self, stage: Stage, status: StageStatus) {
        if stage == Stage::Shutdown || self.next != Some(stage) {
            return;
        }
        self.next = stage.next();
        self.events().publish(notification(stage, status));
    }

    /// Closes admission on the caller and drains dispatch before reaping embedded workers.
    pub fn begin_shutdown(&mut self) -> Option<JoinHandle<()>> {
        self.shutdown_with(flush_diagnostics, || {
            WorkerImages::begin_shutdown()
                .join()
                .expect("finish worker shutdown");
        })
    }

    fn shutdown_with(
        &mut self,
        flush: impl FnOnce(Vec<TraceRecord>) + Send + 'static,
        terminate_workers: impl FnOnce() + Send + 'static,
    ) -> Option<JoinHandle<()>> {
        self.next.take()?;
        let dispatch = self.dispatch.take();
        if let Some((_, bus)) = &dispatch {
            let _ = bus.close_with(notification(Stage::Shutdown, StageStatus::Closing));
        }
        Some(thread::spawn(move || {
            if let Some((runtime, bus)) = &dispatch {
                runtime.block_on(bus.shutdown());
                flush(bus.trace());
            }
            terminate_workers();
        }))
    }
}

fn start_dispatch() -> Result<(Runtime, EventBus), DispatchStartError> {
    let runtime = Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("axlauncher-events")
        .enable_all()
        .build()
        .map_err(|_| DispatchStartError::Runtime)?;
    let bus = {
        let _runtime = runtime.enter();
        EventBus::new(BusConfig::default()).map_err(|_| DispatchStartError::Inventory)?
    };
    Ok((runtime, bus))
}

fn notification(stage: Stage, status: StageStatus) -> EventEnvelope<LifecycleEvent> {
    EventEnvelope::new(
        EventScope::System,
        EventOrigin::System,
        LifecycleEvent { stage, status },
    )
}

fn flush_diagnostics(records: Vec<TraceRecord>) {
    records
        .into_iter()
        .filter(|record| !matches!(record.outcome, TraceOutcome::Dispatched(_)))
        .for_each(|record| {
            LoggingTelemetry.record(Event {
                name: format!(
                    "Event dispatch {}: {:?}",
                    record.event.kind.payload_type, record.outcome
                ),
            });
        });
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/src/desktop/events/lifecycle.rs"]
mod tests;
