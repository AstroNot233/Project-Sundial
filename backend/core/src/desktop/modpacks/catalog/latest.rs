// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::Duration;

use axlauncher_storage::DataDir;
use axlauncher_worker::Cancellation;

use crate::desktop::{
    content_catalog::{Lookup, Provider, Query, ReleaseChannel, VersionSummary, read_provider},
    data::DataRoot,
    on_worker,
};

use super::{CatalogPack, has_archive};

pub(in crate::desktop::modpacks) async fn select(
    data: &DataDir,
    provider: Provider,
    project_id: &str,
    cancel: &Cancellation,
) -> Result<CatalogPack, String> {
    let data = DataRoot(data.clone());
    let project_id = project_id.to_owned();
    let canceled = cancel.clone();
    let lookup = move || on_worker(lookup_release(data, provider, project_id, canceled));
    super::super::blocking(lookup)
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?
}

async fn lookup_release(
    data: DataRoot,
    provider: Provider,
    project_id: String,
    cancel: Cancellation,
) -> Result<CatalogPack, String> {
    tokio::select! {
        biased;
        () = cancel.cancelled() => Err("Modpack installation cancelled.".into()),
        result = tokio::time::timeout(Duration::from_secs(25), find(&data, provider, &project_id)) => {
            result.map_err(|_| "The catalog lookup timed out.".to_owned())?
        }
    }
}

async fn find(
    data: &DataRoot,
    provider: Provider,
    project_id: &str,
) -> Result<CatalogPack, String> {
    let mut cursor = None;
    let mut preview = None;
    loop {
        let query = Query::Versions {
            project_id: project_id.to_owned(),
            cursor,
        };
        let Lookup::Versions(page) = read_provider(Some(data), provider, query).await? else {
            return Err("The catalog returned an unexpected response.".into());
        };
        if let Some(release) = select_from_page(page.items, provider, project_id, &mut preview) {
            return Ok(release);
        }
        let Some(next) = page.next else {
            break;
        };
        cursor = Some(next);
    }
    preview.ok_or_else(|| "No verified modpack archive is available for this project.".into())
}

fn select_from_page(
    items: Vec<VersionSummary>,
    provider: Provider,
    project_id: &str,
    preview: &mut Option<CatalogPack>,
) -> Option<CatalogPack> {
    for version in items
        .into_iter()
        .filter(|version| version.project_id == project_id && has_archive(provider, version))
    {
        let pack = CatalogPack {
            provider,
            project_id: version.project_id,
            version_id: version.id,
            preselected: None,
        };
        if version.channel == Some(ReleaseChannel::Release) {
            return Some(pack);
        }
        preview.get_or_insert(pack);
    }
    None
}
