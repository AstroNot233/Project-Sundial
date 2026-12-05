// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! A thin, non-blocking file sink for the launcher's structured logs.
//!
//! Files are flat daily slices inside a one-level functional module directory:
//! `<logs>/<module>/main-YYYY-MM-DD.log` for the desktop process and
//! `<logs>/<module>/worker-<kind>-YYYY-MM-DD.log` for a worker process.
//! The sink never renames a file; a date change closes the previous handle and
//! opens the new date directly, which keeps Windows file sharing and restart
//! append semantics simple.

mod clock;
mod counters;
mod handle;
mod layer;
mod record;
mod throttle;
mod writer;

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::AtomicU8;
use std::sync::{Arc, Mutex};
use std::thread;

use tracing::level_filters::LevelFilter;

use crate::Metrics;
use crate::cleanup::{ActiveFiles, CleanerHandle, LogMetrics, MIN_SWEEP_INTERVAL, RetentionPolicy};
use crate::log_format::LogFormat;
use crate::log_name::{MAIN_PREFIX, WORKER_PREFIX, valid_worker_kind};
use counters::SinkCounters;
use writer::WriterTask;

pub use crate::log_modules::{KNOWN_LOG_MODULES, route_module};
pub use clock::{Clock, ManualClock, SystemClock, time_zone_or_utc};
pub use handle::{
    DEFAULT_FLUSH_TIMEOUT, DEFAULT_SHUTDOWN_TIMEOUT, FileSinkHandle, ShutdownReport, SinkStats,
};
pub use layer::FileSinkLayer;

/// The default bounded queue between tracing callbacks and the writer thread.
pub const DEFAULT_QUEUE_CAPACITY: usize = 4_096;

thread_local! {
    static WRITER_THREAD: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn on_writer_thread() -> bool {
    WRITER_THREAD.with(|flag| flag.get())
}

pub(super) fn mark_writer_thread() {
    WRITER_THREAD.with(|flag| flag.set(true));
}

/// How a sink decides which module directory receives a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleRouting {
    /// Route every event by its tracing target. Used by the desktop process.
    ByTarget,
    /// Route every event to one validated module. Used by a worker process.
    Fixed { module: &'static str },
}

/// The process identity encoded in file names and JSON records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessKind {
    Main,
    Worker { kind: String },
}

impl ProcessKind {
    /// The file-name prefix, for example `main` or `worker-downloads`.
    pub fn prefix(&self) -> String {
        match self {
            Self::Main => MAIN_PREFIX.to_owned(),
            Self::Worker { kind } => format!("{WORKER_PREFIX}{kind}"),
        }
    }
}

/// File sink configuration. The root is supplied by the caller so the
/// observability crate has no dependency on `axlauncher_storage_layout`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSinkConfig {
    pub directory: PathBuf,
    pub routing: ModuleRouting,
    pub process: ProcessKind,
    pub format: LogFormat,
    pub level: LevelFilter,
    pub queue_capacity: usize,
    pub retention: RetentionPolicy,
}

impl FileSinkConfig {
    /// A desktop-process sink that routes each event by target.
    pub fn main(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
            routing: ModuleRouting::ByTarget,
            process: ProcessKind::Main,
            format: LogFormat::Text,
            level: LevelFilter::INFO,
            queue_capacity: DEFAULT_QUEUE_CAPACITY,
            retention: RetentionPolicy::default(),
        }
    }

    /// A worker-process sink with one fixed module directory.
    pub fn worker(
        directory: impl Into<PathBuf>,
        module: &'static str,
        kind: impl Into<String>,
    ) -> Self {
        Self {
            directory: directory.into(),
            routing: ModuleRouting::Fixed { module },
            process: ProcessKind::Worker { kind: kind.into() },
            format: LogFormat::Text,
            level: LevelFilter::INFO,
            queue_capacity: DEFAULT_QUEUE_CAPACITY,
            retention: RetentionPolicy::default(),
        }
    }
}

/// The error returned when a sink cannot start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSinkError(String);

impl FileSinkError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for FileSinkError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for FileSinkError {}

/// Starts a file sink with the production system clock.
pub fn layer(config: FileSinkConfig) -> Result<(FileSinkLayer, FileSinkHandle), FileSinkError> {
    layer_with_metrics(config, Arc::new(SystemClock::new()), Metrics::global())
}

/// Starts a file sink with an injected clock.
pub fn layer_with_clock(
    config: FileSinkConfig,
    clock: Arc<dyn Clock>,
) -> Result<(FileSinkLayer, FileSinkHandle), FileSinkError> {
    layer_with_metrics(config, clock, Metrics::global())
}

fn layer_with_metrics(
    config: FileSinkConfig,
    clock: Arc<dyn Clock>,
    metrics: Metrics,
) -> Result<(FileSinkLayer, FileSinkHandle), FileSinkError> {
    validate(&config)?;
    let active = Arc::new(ActiveFiles::new());
    let counters = Arc::new(SinkCounters::default());
    let log_metrics = LogMetrics::new(&metrics);
    let cleaner = CleanerHandle::start(
        config.directory.clone(),
        config.retention.clone(),
        Arc::clone(&active),
        log_metrics.clone(),
    )
    .map_err(|error| FileSinkError::new(format!("could not start log cleaner: {error}")))?;
    let trigger = cleaner.trigger();
    let (sender, receiver) = std::sync::mpsc::sync_channel(config.queue_capacity);
    let task = WriterTask::new(
        config.clone(),
        std::process::id(),
        Arc::clone(&active),
        Arc::clone(&counters),
        trigger,
        log_metrics.clone(),
    );
    let writer = thread::Builder::new()
        .name("axlauncher-log-writer".to_owned())
        .spawn(move || writer::run(receiver, task))
        .map_err(|error| {
            let _ = cleaner.shutdown(DEFAULT_SHUTDOWN_TIMEOUT);
            FileSinkError::new(format!("could not start log writer: {error}"))
        })?;
    let level = Arc::new(AtomicU8::new(layer::encode_level(config.level)));
    let sender = Arc::new(Mutex::new(Some(sender)));
    let sink_layer = FileSinkLayer {
        sender: Arc::clone(&sender),
        level: Arc::clone(&level),
        counters: Arc::clone(&counters),
        metrics: log_metrics.clone(),
        clock,
        routing: config.routing,
        process: config.process,
    };
    let handle = FileSinkHandle::new(handle::HandleParts {
        sender,
        writer,
        cleaner,
        counters,
        level,
        metrics: log_metrics,
    });
    Ok((sink_layer, handle))
}

fn validate(config: &FileSinkConfig) -> Result<(), FileSinkError> {
    if config.directory.as_os_str().is_empty() {
        return Err(FileSinkError::new("the log directory is empty"));
    }
    if let ModuleRouting::Fixed { module } = config.routing
        && !KNOWN_LOG_MODULES.contains(&module)
    {
        return Err(FileSinkError::new(format!("unknown log module {module:?}")));
    }
    if let ProcessKind::Worker { kind } = &config.process
        && !valid_worker_kind(kind)
    {
        return Err(FileSinkError::new(format!("invalid worker kind {kind:?}")));
    }
    if config.queue_capacity == 0 {
        return Err(FileSinkError::new(
            "the log queue capacity must be positive",
        ));
    }
    if config.retention.sweep_interval < MIN_SWEEP_INTERVAL {
        return Err(FileSinkError::new(
            "the log sweep interval is below the minimum",
        ));
    }
    if config.retention.max_entries_per_dir == 0 {
        return Err(FileSinkError::new(
            "the log scan entry limit must be positive",
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/observability/src/file_sink/test_support.rs"]
mod test_support;

#[cfg(test)]
#[path = "../../../../tests/backend/owners/observability/src/file_sink.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../tests/backend/owners/observability/src/file_sink/lifecycle.rs"]
mod lifecycle_tests;
