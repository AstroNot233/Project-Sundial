// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io;

use axlauncher_core::observability;
use axlauncher_core::storage::{DataDir, DataPath};

/// Starts file logging under the same data snapshot used by desktop startup.
pub(crate) fn initialize(paths: &io::Result<DataDir>) {
    let result = match paths {
        Ok(paths) => observability::init_main_from_environment(paths.path(DataPath::Logs)),
        Err(error) => {
            eprintln!("Could not resolve the launcher data directory: {error}");
            observability::init_from_environment()
        }
    };
    if let Err(error) = result {
        eprintln!("Could not initialize logging: {error}");
    }
}

/// Flushes and joins the desktop file sink. Repeated calls are harmless.
pub(crate) fn shutdown() {
    if let Some(report) = observability::shutdown()
        && report.timed_out
    {
        eprintln!("axlauncher file logging: desktop shutdown timed out");
    }
}
