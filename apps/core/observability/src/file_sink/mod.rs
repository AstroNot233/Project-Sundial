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

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU8;
use std::thread;

use tracing::level_filters::LevelFilter;

use crate::cleanup::{ActiveFiles, CleanerHandle, RetentionPolicy};
use crate::log_format::LogFormat;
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
            Self::Main => "main".to_owned(),
            Self::Worker { kind } => format!("worker-{kind}"),
        }
    }

    /// The process label written to JSON.
    pub fn label(&self) -> String {
        self.prefix()
    }
}

/// The calendar zone used to choose a daily file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LogTimeZone {
    /// The injected clock's own system-local zone.
    #[default]
    Local,
    /// Convert every timestamp to UTC before taking its date.
    Utc,
}

/// File sink configuration. The root is supplied by the caller so the
/// observability crate has no dependency on `axlauncher_storage_layout`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSinkConfig {
    pub directory: PathBuf,
    pub routing: ModuleRouting,
    pub process: ProcessKind,
    pub format: LogFormat,
    pub timezone: LogTimeZone,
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
            timezone: LogTimeZone::Local,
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
            timezone: LogTimeZone::Local,
            level: LevelFilter::INFO,
            queue_capacity: DEFAULT_QUEUE_CAPACITY,
            retention: RetentionPolicy::default(),
        }
    }

    /// Builds a main-process configuration from the file logging environment.
    pub fn main_from_environment(directory: impl Into<PathBuf>, format: LogFormat) -> Option<Self> {
        Self::from_environment(
            directory,
            ModuleRouting::ByTarget,
            ProcessKind::Main,
            format,
        )
    }

    /// Builds a worker-process configuration from the file logging environment.
    pub fn worker_from_environment(
        directory: impl Into<PathBuf>,
        module: &'static str,
        kind: impl Into<String>,
        format: LogFormat,
    ) -> Option<Self> {
        Self::from_environment(
            directory,
            ModuleRouting::Fixed { module },
            ProcessKind::Worker { kind: kind.into() },
            format,
        )
    }

    /// A `None` result means `AXLAUNCHER_LOG_FILE` disabled file output.
    pub fn from_environment(
        directory: impl Into<PathBuf>,
        routing: ModuleRouting,
        process: ProcessKind,
        format: LogFormat,
    ) -> Option<Self> {
        let toggle = std::env::var("AXLAUNCHER_LOG_FILE").ok();
        if !file_logging_enabled(toggle.as_deref()) {
            return None;
        }
        Some(Self {
            directory: directory.into(),
            routing,
            process,
            format,
            timezone: LogTimeZone::Local,
            level: file_level_from_environment(),
            queue_capacity: DEFAULT_QUEUE_CAPACITY,
            retention: RetentionPolicy::default(),
        })
    }

    /// The file-independent level, defaulting to `INFO`.
    pub fn file_level() -> LevelFilter {
        file_level_from_environment()
    }

    /// Parses a tracing level name without failing on unknown values.
    pub fn parse_level(name: &str) -> Option<LevelFilter> {
        match name.trim().to_ascii_lowercase().as_str() {
            "trace" => Some(LevelFilter::TRACE),
            "debug" => Some(LevelFilter::DEBUG),
            "info" => Some(LevelFilter::INFO),
            "warn" | "warning" => Some(LevelFilter::WARN),
            "error" => Some(LevelFilter::ERROR),
            "off" => Some(LevelFilter::OFF),
            _ => None,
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
    layer_with_clock(config, Arc::new(SystemClock::new()))
}

/// Starts a file sink with an injected clock.
pub fn layer_with_clock(
    config: FileSinkConfig,
    clock: Arc<dyn Clock>,
) -> Result<(FileSinkLayer, FileSinkHandle), FileSinkError> {
    validate(&config)?;
    let active = Arc::new(ActiveFiles::new());
    let counters = Arc::new(SinkCounters::default());
    let cleaner = CleanerHandle::start(
        config.directory.clone(),
        config.retention.clone(),
        Arc::clone(&active),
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
    );
    let writer = thread::Builder::new()
        .name("axlauncher-log-writer".to_owned())
        .spawn(move || writer::run(receiver, task))
        .map_err(|error| {
            let _ = cleaner.shutdown(DEFAULT_SHUTDOWN_TIMEOUT);
            FileSinkError::new(format!("could not start log writer: {error}"))
        })?;
    let level = Arc::new(AtomicU8::new(layer::encode_level(config.level)));
    let sink_layer = FileSinkLayer {
        sender: sender.clone(),
        level: Arc::clone(&level),
        counters: Arc::clone(&counters),
        clock,
        timezone: config.timezone,
        routing: config.routing,
        process: config.process,
    };
    let handle = FileSinkHandle::new(handle::HandleParts {
        sender,
        writer,
        cleaner,
        counters,
        level,
    });
    Ok((sink_layer, handle))
}

/// True unless `AXLAUNCHER_LOG_FILE` names a false value. The default is on.
pub fn file_logging_enabled(value: Option<&str>) -> bool {
    !value.is_some_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        )
    })
}

fn file_level_from_environment() -> LevelFilter {
    std::env::var("AXLAUNCHER_LOG_FILE_LEVEL")
        .ok()
        .and_then(|value| FileSinkConfig::parse_level(&value))
        .unwrap_or(LevelFilter::INFO)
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
    if let ProcessKind::Worker { kind } = &config.process {
        let valid = !kind.is_empty()
            && kind.len() <= 48
            && kind.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
            });
        if !valid {
            return Err(FileSinkError::new(format!("invalid worker kind {kind:?}")));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/observability/src/file_sink/test_support.rs"]
mod test_support;

#[cfg(test)]
#[path = "../../../../../tests/apps/core/observability/src/file_sink.rs"]
mod tests;
