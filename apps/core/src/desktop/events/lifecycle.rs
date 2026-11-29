// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU16;
use std::thread::{self, JoinHandle};

use axlauncher_event::{
    BusConfig, Diagnostics, EventBus, EventCategory, EventEnvelope, EventOrigin, EventPayload,
    EventScope, LifecyclePhase,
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
    dispatch: Option<Dispatch>,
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
        let dispatch = match Dispatch::start() {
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
            .map_or_else(DesktopEvents::default, Dispatch::events)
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
        self.shutdown_with(
            |_| {},
            || {
                WorkerImages::begin_shutdown()
                    .join()
                    .expect("finish worker shutdown");
            },
        )
    }

    fn shutdown_with(
        &mut self,
        after_flush: impl FnOnce(&EventBus) + Send + 'static,
        terminate_workers: impl FnOnce() + Send + 'static,
    ) -> Option<JoinHandle<()>> {
        self.next.take()?;
        let Some(dispatch) = self.dispatch.take() else {
            return Some(thread::spawn(terminate_workers));
        };
        dispatch.close();
        Some(thread::spawn(move || {
            dispatch.drain(after_flush);
            terminate_workers();
        }))
    }
}

struct Dispatch {
    runtime: Runtime,
    bus: EventBus,
    reporter: tokio::task::JoinHandle<()>,
}

impl Dispatch {
    fn start() -> Result<Self, DispatchStartError> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("axlauncher-events")
            .enable_all()
            .build()
            .map_err(|_| DispatchStartError::Runtime)?;
        let (bus, diagnostics) = {
            let _runtime = runtime.enter();
            EventBus::with_diagnostics(BusConfig::default())
                .map_err(|_| DispatchStartError::Inventory)?
        };
        let reporter = runtime.spawn(report_diagnostics(diagnostics));
        Ok(Self {
            runtime,
            bus,
            reporter,
        })
    }

    fn events(&self) -> DesktopEvents {
        DesktopEvents::with_bus(self.bus.clone())
    }

    fn close(&self) {
        let shutdown = notification(Stage::Shutdown, StageStatus::Closing);
        let _ = self.bus.close_with(shutdown);
    }

    fn drain(self, after_flush: impl FnOnce(&EventBus)) {
        self.runtime.block_on(self.bus.shutdown());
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
        LoggingTelemetry.record(Event {
            name: format!("Event diagnostics queue omitted {missed} failure records"),
        });
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/src/desktop/events/lifecycle.rs"]
mod tests;
