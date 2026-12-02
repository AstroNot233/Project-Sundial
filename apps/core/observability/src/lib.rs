// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#![forbid(unsafe_code)]

//! Structured logs, spans, metrics and lifecycle hooks.
//!
//! The launcher uses one observability vocabulary across the event bus, worker
//! IPC, install and launch attempts, storage commits and network clients.
//! Callers pass credential-free values only. [`Secret`] and [`UrlSummary`]
//! make that rule hard to break by accident.

mod cleanup;
mod diagnostic;
pub mod file_sink;
mod hooks;
mod log_format;
mod log_fs;
mod log_modules;
mod log_name;
mod logs;
pub mod metric;
mod metrics;
mod redact;
mod spans;
mod trace;

pub use cleanup::{
    ActiveFiles, CleanerHandle, DEFAULT_MAX_ENTRIES_PER_DIR, DEFAULT_RECENT_MTIME_GUARD,
    DEFAULT_RETENTION_DAYS, DEFAULT_SWEEP_INTERVAL, MIN_SWEEP_INTERVAL, RetentionPolicy,
    SweepReport, sweep_root,
};
pub use diagnostic::{EventObservation, HookFailure, OperationObservation, Outcome};
pub use file_sink::{
    Clock, DEFAULT_FLUSH_TIMEOUT, DEFAULT_QUEUE_CAPACITY, DEFAULT_SHUTDOWN_TIMEOUT, FileSinkConfig,
    FileSinkError, FileSinkHandle, FileSinkLayer, ManualClock, ModuleRouting, ProcessKind,
    ShutdownReport, SinkStats, SystemClock, layer, layer_with_clock, time_zone_or_utc,
};
pub use hooks::{Hook, HookHandle, HookRegistry};
pub use log_format::LogFormat;
pub use log_modules::{KNOWN_LOG_MODULES, known_log_module, route_module};
pub use logs::{
    LogConfig, LogInitError, LogOutput, fatal, flush, init, init_from_environment,
    init_main_from_environment, init_worker_diagnostics_from_environment,
    init_worker_from_environment, set_file_level, set_level, shutdown,
};
pub use metrics::{
    Counter, Gauge, Histogram, HistogramBucket, HistogramSnapshot, Metrics, MetricsSnapshot,
};
pub use redact::{Redacted, Secret, UrlSummary, redact, redact_url};
pub use spans::{
    OperationGuard, event_span, instrument_result, operation_span, record_error, record_outcome,
};
pub use trace::TraceContext;
