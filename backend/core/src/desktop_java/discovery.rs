// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Machine-wide Java discovery merged into the saved Java list.

use std::path::PathBuf;
use std::time::Instant;

use axlauncher_launch::SystemJava;
use axlauncher_observability::{Metrics, TraceContext, metric, operation_span};
use axlauncher_state::javas;
use axlauncher_storage::{DataDir, DataPath};

use super::{JavaCatalog, JavaCatalogError, catalog, inspector, register};

/// Loads the Java list at application startup, discovering only when it is empty.
pub fn startup(data: &DataDir) -> Result<JavaCatalog, JavaCatalogError> {
    let saved = javas::load(data)?;
    if !saved.is_empty() {
        return Ok(catalog(data, saved));
    }
    check_system_access()?;
    discover_with(
        data,
        true,
        axlauncher_java_discovery::scan,
        SystemJava::from_environment,
    )
}

/// Scans the machine and merges the results into the saved Java list.
pub fn discover(data: &DataDir) -> Result<JavaCatalog, JavaCatalogError> {
    check_system_access()?;
    discover_with(
        data,
        false,
        axlauncher_java_discovery::scan,
        SystemJava::from_environment,
    )
}

fn check_system_access() -> Result<(), JavaCatalogError> {
    if crate::desktop::system_access::enabled() {
        return Ok(());
    }
    Err(JavaCatalogError::Discovery(
        "System Java discovery is not enabled in this process.".into(),
    ))
}

pub(super) fn discover_with(
    data: &DataDir,
    only_if_empty: bool,
    scan: impl FnOnce() -> Vec<PathBuf>,
    inspect: impl FnOnce() -> SystemJava,
) -> Result<JavaCatalog, JavaCatalogError> {
    let saved = javas::load(data)?;
    if only_if_empty && !saved.is_empty() {
        return Ok(catalog(data, saved));
    }
    let started = Instant::now();
    let _span = operation_span("java.discovery", TraceContext::root()).entered();
    let metrics = Metrics::global();
    let candidates = scan();
    metrics.counter(metric::JAVA_DISCOVERY_RUNS).inc();
    metrics
        .counter(metric::JAVA_DISCOVERY_CANDIDATES)
        .add(candidates.len() as u64);
    metrics
        .histogram(metric::JAVA_DISCOVERY_DURATION)
        .observe(started.elapsed());
    let found = inspect()
        .with_runtime_roots(vec![data.path(DataPath::JavaVersions).to_owned()])
        .discover_with_candidates(candidates);
    let inspector = inspector(data);
    let saved = javas::update(data, |saved| {
        if !only_if_empty || saved.is_empty() {
            register(&inspector, saved, &found);
        }
        saved.clone()
    })?;
    Ok(catalog(data, saved))
}

#[cfg(test)]
#[path = "../../../../tests/backend/core/src/desktop_java/discovery.rs"]
mod tests;
