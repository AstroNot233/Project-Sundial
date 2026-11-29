// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Observability: event sink and spans.

use std::io::{self, Write};

use axlauncher_spi::{Event, Telemetry};

/// Writes events to a log target; a real exporter replaces it.
#[derive(Debug, Default)]
pub struct LoggingTelemetry;

impl Telemetry for LoggingTelemetry {
    fn record(&self, event: Event) {
        let _ = writeln!(io::stderr().lock(), "[telemetry] {}", event.name);
    }
}
