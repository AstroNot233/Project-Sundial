// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Version catalogs used by the profile creation form.

use std::future::Future;
use std::time::Duration;

use axlauncher_install::vanilla;
use axlauncher_observability::{Metrics, TraceContext, metric, operation_span};
use axlauncher_spi::{LoaderError, LoaderKind, LoaderVersion, ModLoader};

use crate::desktop::on_worker;
use crate::desktop::settings::DownloadOptions;

pub use axlauncher_loader::supported_kinds as supported_loaders;

const CATALOG_TIMEOUT: Duration = Duration::from_secs(15);

/// The Minecraft catalog. Call from a worker rather than the UI thread.
pub fn minecraft_versions(options: DownloadOptions) -> Result<vanilla::MinecraftCatalog, String> {
    let network = options.network()?;
    catalog_request(vanilla::versions(&network))
}

/// The versions a supported loader offers for this game, possibly none.
pub fn loader_versions(
    options: DownloadOptions,
    kind: LoaderKind,
    game_version: &str,
) -> Result<Vec<LoaderVersion>, String> {
    catalog_request(async {
        let provider = axlauncher_loader::provider(options.network()?, kind)
            .map_err(|error| error.to_string())?;
        match provider.versions(game_version).await {
            Ok(versions) => Ok(versions),
            Err(LoaderError::NoVersions { .. }) => Ok(Vec::new()),
            Err(error) => Err(error.to_string()),
        }
    })
}

fn catalog_request<T>(request: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    let started = std::time::Instant::now();
    let _span = operation_span("catalog.request", TraceContext::root()).entered();
    let metrics = Metrics::global();
    metrics.counter(metric::NETWORK_REQUESTS).inc();
    let result = on_worker(async {
        tokio::time::timeout(CATALOG_TIMEOUT, request)
            .await
            .map_err(|_| "The request timed out.".to_owned())?
    })
    .map_err(|error| error.to_string())
    .and_then(std::convert::identity);
    metrics
        .histogram(metric::NETWORK_DURATION)
        .observe(started.elapsed());
    if result.is_err() {
        metrics.counter(metric::NETWORK_FAILURES).inc();
    }
    result
}
