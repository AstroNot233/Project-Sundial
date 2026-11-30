// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#![forbid(unsafe_code)]

//! Structured logs, spans, metrics and lifecycle hooks.
//!
//! The launcher uses one observability vocabulary across the event bus, worker
//! IPC, install and launch attempts, storage commits and network clients.
//! Callers pass credential-free values only. [`Secret`] and [`UrlSummary`]
//! make that rule hard to break by accident.

mod diagnostic;
mod hooks;
mod logs;
pub mod metric;
mod metrics;
mod redact;
mod spans;
mod trace;

pub use diagnostic::{EventObservation, HookFailure, OperationObservation, Outcome};
pub use hooks::{Hook, HookHandle, HookRegistry};
pub use logs::{LogConfig, LogFormat, LogInitError, fatal, init, init_from_environment};
pub use metrics::{
    Counter, Gauge, Histogram, HistogramBucket, HistogramSnapshot, Metrics, MetricsSnapshot,
};
pub use redact::{Redacted, Secret, UrlSummary, redact, redact_url};
pub use spans::{
    OperationGuard, event_span, instrument_result, operation_span, record_error, record_outcome,
};
pub use trace::TraceContext;
