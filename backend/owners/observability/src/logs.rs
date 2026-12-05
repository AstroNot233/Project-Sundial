// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::ffi::OsStr;
use std::fmt;
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::{Mutex, Once, OnceLock};
use std::time::Duration;

use tracing::level_filters::LevelFilter;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt as tracing_fmt;
use tracing_subscriber::prelude::*;
use tracing_subscriber::registry::Registry;
use tracing_subscriber::reload;

use crate::file_sink::{
    DEFAULT_FLUSH_TIMEOUT, DEFAULT_SHUTDOWN_TIMEOUT, FileSinkConfig, FileSinkHandle, FileSinkLayer,
    ShutdownReport,
};
pub use crate::log_format::LogFormat;

const FILE_ENABLED: &str = "AXLAUNCHER_LOG_FILE";
const FILE_LEVEL: &str = "AXLAUNCHER_LOG_FILE_LEVEL";
const DEFAULT_PANIC_FLUSH_TIMEOUT: Duration = Duration::from_secs(1);

/// Where the installed subscriber writes its events.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum LogOutput {
    #[default]
    Stderr,
    /// Worker diagnostics reserved for the host's bounded stderr forwarder.
    WorkerDiagnostics,
    File(FileSinkConfig),
    StderrAndFile(FileSinkConfig),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogConfig {
    pub filter: String,
    pub format: LogFormat,
    pub ansi: bool,
    pub output: LogOutput,
}

impl LogConfig {
    /// Local development keeps launcher debug logs and avoids third-party
    /// dependency noise.
    pub fn local() -> Self {
        Self {
            filter: std::env::var("AXLAUNCHER_LOG")
                .unwrap_or_else(|_| "info,axlauncher=debug".to_owned()),
            format: format_from_environment(),
            ansi: std::env::var_os("NO_COLOR").is_none(),
            output: LogOutput::Stderr,
        }
    }

    /// CI keeps warnings and launcher info, with machine-readable fields.
    pub fn ci() -> Self {
        Self {
            filter: std::env::var("AXLAUNCHER_LOG")
                .unwrap_or_else(|_| "warn,axlauncher=info".to_owned()),
            format: format_from_environment(),
            ansi: false,
            output: LogOutput::Stderr,
        }
    }

    pub fn from_environment() -> Self {
        let mut config = if std::env::var_os("CI").is_some() {
            Self::ci()
        } else {
            Self::local()
        };
        if let Ok(filter) = std::env::var("AXLAUNCHER_LOG") {
            config.filter = filter;
        }
        if let Ok(format) = std::env::var("AXLAUNCHER_LOG_FORMAT") {
            config.format = parse_format(&format);
        }
        config
    }

    fn with_file_output(mut self, mut sink: FileSinkConfig, file_only: bool) -> Self {
        sink.format = self.format;
        sink.level = file_level_from_environment();
        if file_logging_enabled() {
            self.output = file_output(sink, file_only);
        } else if file_only {
            use_worker_diagnostics(&mut self);
        }
        self
    }
}

fn file_output(sink: FileSinkConfig, file_only: bool) -> LogOutput {
    if file_only {
        LogOutput::File(sink)
    } else {
        LogOutput::StderrAndFile(sink)
    }
}

fn use_worker_diagnostics(config: &mut LogConfig) {
    config.output = LogOutput::WorkerDiagnostics;
    config.format = LogFormat::Text;
    config.ansi = false;
}

fn format_from_environment() -> LogFormat {
    std::env::var("AXLAUNCHER_LOG_FORMAT")
        .map(|format| parse_format(&format))
        .unwrap_or(LogFormat::Text)
}

fn parse_format(format: &str) -> LogFormat {
    if format.eq_ignore_ascii_case("json") {
        LogFormat::Json
    } else {
        LogFormat::Text
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogInitError(String);

impl fmt::Display for LogInitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for LogInitError {}

struct InstalledLogging {
    reload: reload::Handle<EnvFilter, Registry>,
    file: Mutex<Option<FileSinkHandle>>,
}

static INIT: OnceLock<Result<InstalledLogging, String>> = OnceLock::new();

/// Installs the process-wide subscriber once.
pub fn init(config: LogConfig) -> Result<(), LogInitError> {
    match INIT.get_or_init(|| install(config)) {
        Ok(installed) => {
            if installed
                .file
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_some()
            {
                install_panic_hook();
            }
            Ok(())
        }
        Err(error) => Err(LogInitError(error.clone())),
    }
}

pub fn init_from_environment() -> Result<(), LogInitError> {
    init(LogConfig::from_environment())
}

/// Installs the bounded stderr subscriber used when worker handoff is unavailable.
pub fn init_worker_diagnostics_from_environment() -> Result<(), LogInitError> {
    let mut config = LogConfig::from_environment();
    use_worker_diagnostics(&mut config);
    init(config)
}

/// Starts the desktop sink under an already-resolved launcher logs root.
pub fn init_main_from_environment(directory: impl Into<PathBuf>) -> Result<(), LogInitError> {
    init(LogConfig::from_environment().with_file_output(FileSinkConfig::main(directory), false))
}

/// Starts a worker sink under the desktop-resolved logs root.
pub fn init_worker_from_environment(
    directory: impl Into<PathBuf>,
    module: &'static str,
    kind: impl Into<String>,
) -> Result<(), LogInitError> {
    init(
        LogConfig::from_environment()
            .with_file_output(FileSinkConfig::worker(directory, module, kind), true),
    )
}

fn file_logging_enabled() -> bool {
    match std::env::var_os(FILE_ENABLED) {
        None => true,
        Some(value) => parse_file_logging_enabled(&value).unwrap_or_else(|| {
            eprintln!(
                "axlauncher: ignoring invalid {FILE_ENABLED}={value:?}; file logging remains enabled"
            );
            true
        }),
    }
}

fn parse_file_logging_enabled(value: &OsStr) -> Option<bool> {
    match value.to_str()?.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" | "enabled" => Some(true),
        "0" | "false" | "off" | "no" | "disabled" => Some(false),
        _ => None,
    }
}

fn file_level_from_environment() -> LevelFilter {
    match std::env::var(FILE_LEVEL) {
        Ok(value) => parse_file_level(&value).unwrap_or_else(|| {
            eprintln!(
                "axlauncher: ignoring invalid {FILE_LEVEL}={value:?}; file logging uses INFO"
            );
            LevelFilter::INFO
        }),
        Err(std::env::VarError::NotPresent) => LevelFilter::INFO,
        Err(std::env::VarError::NotUnicode(_)) => {
            eprintln!("axlauncher: {FILE_LEVEL} is not Unicode; file logging uses INFO");
            LevelFilter::INFO
        }
    }
}

fn parse_file_level(value: &str) -> Option<LevelFilter> {
    match value.trim().to_ascii_lowercase().as_str() {
        "off" => Some(LevelFilter::OFF),
        "error" => Some(LevelFilter::ERROR),
        "warn" | "warning" => Some(LevelFilter::WARN),
        "info" => Some(LevelFilter::INFO),
        "debug" => Some(LevelFilter::DEBUG),
        "trace" => Some(LevelFilter::TRACE),
        _ => None,
    }
}

fn install(mut config: LogConfig) -> Result<InstalledLogging, String> {
    let filter = EnvFilter::try_new(&config.filter).unwrap_or_else(|_| EnvFilter::new("warn"));
    let (reload_layer, reload_handle) = reload::Layer::<EnvFilter, Registry>::new(filter);
    let (file_layer, file_handle) = build_file_layer_or_degrade(&mut config)?;
    let uses_stderr = !matches!(config.output, LogOutput::File(_));
    let console_filter = if matches!(config.output, LogOutput::WorkerDiagnostics) {
        LevelFilter::WARN
    } else {
        LevelFilter::TRACE
    };
    let result = match config.format {
        LogFormat::Text => {
            let console = uses_stderr.then(|| {
                tracing_fmt::layer()
                    .with_ansi(config.ansi)
                    .with_writer(std::io::stderr)
                    .with_filter(console_filter)
            });
            tracing_subscriber::registry()
                .with(reload_layer)
                .with(console)
                .with(file_layer)
                .try_init()
        }
        LogFormat::Json => {
            let console = uses_stderr.then(|| {
                tracing_fmt::layer()
                    .with_ansi(config.ansi)
                    .with_writer(std::io::stderr)
                    .json()
                    .with_filter(console_filter)
            });
            tracing_subscriber::registry()
                .with(reload_layer)
                .with(console)
                .with(file_layer)
                .try_init()
        }
    };
    match result {
        Ok(()) => Ok(InstalledLogging {
            reload: reload_handle,
            file: Mutex::new(file_handle),
        }),
        Err(error) => {
            let already_installed = error.to_string().contains("already");
            shutdown_file(file_handle);
            if already_installed {
                existing_subscriber_result(&config, reload_handle)
            } else {
                Err(error.to_string())
            }
        }
    }
}

fn build_file_layer(
    output: &LogOutput,
) -> Result<(Option<FileSinkLayer>, Option<FileSinkHandle>), String> {
    let sink = match output {
        LogOutput::Stderr | LogOutput::WorkerDiagnostics => return Ok((None, None)),
        LogOutput::File(sink) | LogOutput::StderrAndFile(sink) => sink,
    };
    let (layer, handle) =
        crate::file_sink::layer(sink.clone()).map_err(|error| error.to_string())?;
    Ok((Some(layer), Some(handle)))
}

fn build_file_layer_or_degrade(
    config: &mut LogConfig,
) -> Result<(Option<FileSinkLayer>, Option<FileSinkHandle>), String> {
    match build_file_layer(&config.output) {
        Ok(parts) => Ok(parts),
        Err(error) if matches!(config.output, LogOutput::StderrAndFile(_)) => {
            eprintln!("axlauncher file logging unavailable: {error}");
            Ok((None, None))
        }
        Err(error) if matches!(config.output, LogOutput::File(_)) => {
            eprintln!("axlauncher file logging unavailable: {error}");
            use_worker_diagnostics(config);
            Ok((None, None))
        }
        Err(error) => Err(error),
    }
}

fn shutdown_file(handle: Option<FileSinkHandle>) {
    if let Some(handle) = handle {
        let report = handle.shutdown(DEFAULT_SHUTDOWN_TIMEOUT);
        if report.timed_out {
            eprintln!("axlauncher file logging: shutdown timed out");
        }
    }
}

fn existing_subscriber_result(
    config: &LogConfig,
    reload: reload::Handle<EnvFilter, Registry>,
) -> Result<InstalledLogging, String> {
    if matches!(
        config.output,
        LogOutput::Stderr | LogOutput::WorkerDiagnostics
    ) {
        return Ok(InstalledLogging {
            reload,
            file: Mutex::new(None),
        });
    }
    Err("a subscriber is already installed; file logging unavailable".to_owned())
}

/// Replaces the console `EnvFilter`. An invalid expression keeps the old one.
pub fn set_level(filter: &str) -> Result<(), LogInitError> {
    let installed = match INIT.get() {
        Some(Ok(installed)) => installed,
        Some(Err(error)) => return Err(LogInitError(error.clone())),
        None => return Err(LogInitError("logging is not initialized".to_owned())),
    };
    apply_filter(&installed.reload, filter)
}

fn apply_filter(
    handle: &reload::Handle<EnvFilter, Registry>,
    filter: &str,
) -> Result<(), LogInitError> {
    let parsed = EnvFilter::try_new(filter)
        .map_err(|error| LogInitError(format!("invalid log filter: {error}")))?;
    handle
        .modify(|current| *current = parsed)
        .map_err(|error| LogInitError(error.to_string()))
}

/// Changes the file-only level. Returns false when no file sink is installed.
pub fn set_file_level(level: LevelFilter) -> bool {
    let Some(logging) = installed() else {
        return false;
    };
    let guard = logging
        .file
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match guard.as_ref() {
        Some(handle) => {
            handle.set_file_level(level);
            true
        }
        None => false,
    }
}

/// Flushes records already queued for the file sink.
pub fn flush() -> bool {
    let Some(logging) = installed() else {
        return false;
    };
    let guard = logging
        .file
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match guard.as_ref() {
        Some(handle) => handle.flush(DEFAULT_FLUSH_TIMEOUT),
        None => true,
    }
}

/// Stops the file sink once and returns its final report.
pub fn shutdown() -> Option<ShutdownReport> {
    let logging = installed()?;
    let handle = logging
        .file
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()?;
    Some(handle.shutdown(DEFAULT_SHUTDOWN_TIMEOUT))
}

/// Best-effort flush called from the panic hook before unwinding starts.
pub(crate) fn flush_after_panic() -> bool {
    if crate::file_sink::on_writer_thread() {
        return false;
    }
    let Some(logging) = installed() else {
        return false;
    };
    let Ok(file) = logging.file.try_lock() else {
        return false;
    };
    file.as_ref()
        .is_some_and(|handle| handle.flush_after_panic(DEFAULT_PANIC_FLUSH_TIMEOUT))
}

fn installed() -> Option<&'static InstalledLogging> {
    match INIT.get() {
        Some(Ok(installed)) => Some(installed),
        _ => None,
    }
}

static PANIC_HOOK: Once = Once::new();

fn install_panic_hook() {
    PANIC_HOOK.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            record_panic(info);
            flush_before_panic();
            previous(info);
        }));
    });
}

fn record_panic(info: &panic::PanicHookInfo<'_>) {
    if crate::file_sink::on_writer_thread() {
        return;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        let location = info
            .location()
            .map_or_else(|| "unknown".to_owned(), ToString::to_string);
        tracing::error!(
            target: "axlauncher::panic",
            location = %location,
            "panic: {}",
            panic_payload(info.payload())
        );
    }));
    if result.is_err() {
        eprintln!("axlauncher file logging: panic record failed");
    }
}

fn panic_payload(payload: &(dyn std::any::Any + Send)) -> &str {
    if let Some(message) = payload.downcast_ref::<&str>() {
        return message;
    }
    if let Some(message) = payload.downcast_ref::<String>() {
        return message.as_str();
    }
    "non-string panic payload"
}

fn flush_before_panic() {
    if panic::catch_unwind(AssertUnwindSafe(flush_after_panic)).is_err() {
        eprintln!("axlauncher file logging: panic flush failed");
    }
}

/// Reports a fatal failure after the structured log may not be available.
pub fn fatal(message: &str) {
    tracing::error!(target: "axlauncher::fatal", "{message}");
    eprintln!("{message}");
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/observability/src/logs.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../tests/backend/owners/observability/src/logs/lifecycle.rs"]
mod lifecycle_tests;
