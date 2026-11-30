// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fmt;
use std::sync::OnceLock;

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt as tracing_fmt;
use tracing_subscriber::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Text,
    Json,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogConfig {
    pub filter: String,
    pub format: LogFormat,
    pub ansi: bool,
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
        }
    }

    /// CI keeps warnings and launcher info, with machine-readable fields.
    pub fn ci() -> Self {
        Self {
            filter: std::env::var("AXLAUNCHER_LOG")
                .unwrap_or_else(|_| "warn,axlauncher=info".to_owned()),
            format: format_from_environment(),
            ansi: false,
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

static INIT: OnceLock<Result<(), String>> = OnceLock::new();

/// Installs the process-wide subscriber once.
pub fn init(config: LogConfig) -> Result<(), LogInitError> {
    match INIT.get_or_init(|| install(config)) {
        Ok(()) => Ok(()),
        Err(error) => Err(LogInitError(error.clone())),
    }
}

pub fn init_from_environment() -> Result<(), LogInitError> {
    init(LogConfig::from_environment())
}

fn install(config: LogConfig) -> Result<(), String> {
    let filter = EnvFilter::try_new(&config.filter).unwrap_or_else(|_| EnvFilter::new("warn"));
    let layer = tracing_fmt::layer()
        .with_ansi(config.ansi)
        .with_writer(std::io::stderr);
    let result = match config.format {
        LogFormat::Json => tracing_subscriber::registry()
            .with(filter)
            .with(layer.json())
            .try_init(),
        LogFormat::Text => tracing_subscriber::registry()
            .with(filter)
            .with(layer)
            .try_init(),
    };
    match result {
        Ok(()) => Ok(()),
        Err(error) if error.to_string().contains("already") => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// Reports a fatal failure after the structured log may not be available.
pub fn fatal(message: &str) {
    tracing::error!(target: "axlauncher::fatal", "{message}");
    eprintln!("{message}");
}

#[cfg(test)]
#[path = "../../../../tests/apps/core/observability/src/logs.rs"]
mod tests;
