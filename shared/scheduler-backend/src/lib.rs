// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Backend scheduling and pipeline finalization.
//!
//! This package is the backend half of the scheduler library family. Core is
//! its only production consumer. It never names an owner or the production
//! event bus; the `Finalizer` callbacks supplied by core perform both.

mod context;
mod lane;
mod limits;
mod pipeline;
mod scheduler;

pub use axlauncher_scheduler::{
    CallbackOptions, EventEnvelope, EventId, EventMetadata, EventOrigin, EventPayload, EventScope,
    HandlerOutcome, Reply, SchedulerError,
};
pub use context::{Cancellation, CommandContext};
pub use limits::Limits;
pub use pipeline::{Command, DispatchObservation, Finalizer, Handler, Pipeline};
pub use scheduler::BackendScheduler;
