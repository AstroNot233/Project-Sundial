// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Frontend-facing scheduling.
//!
//! This package is the common half of the scheduler library family. It owns
//! the asynchronous reply type, UI admission and the frontend role instance.
//! Backend queues, handlers and pipelines live in
//! `axlauncher_scheduler_backend` so a frontend build cannot name them.

mod error;
mod frontend;
mod reply;

#[cfg(test)]
#[path = "../../../tests/shared/scheduler/src/reply.rs"]
mod reply_tests;

#[cfg(test)]
#[path = "../../../tests/shared/scheduler/src/frontend.rs"]
mod frontend_tests;

pub use axlauncher_event::{
    CallbackOptions, EventEnvelope, EventId, EventMetadata, EventOrigin, EventPayload, EventScope,
    HandlerOutcome,
};
pub use error::SchedulerError;
pub use frontend::{FrontendScheduler, UiKey};
pub use reply::Reply;
