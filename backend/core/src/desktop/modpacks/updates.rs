// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU16;
use std::time::Duration;

use axlauncher_domain::pack::PackLink;
use axlauncher_event::{
    CallbackOptions, EventCategory, EventEnvelope, EventOrigin, EventPayload, EventScope,
    LifecyclePhase,
};
use axlauncher_scheduler_backend::Reply;

use crate::desktop::{
    content::{ContentClient, ContentInstance},
    content_catalog::{self, Lookup, Provider, Query, ReleaseChannel, VersionSummary},
    data::DataRoot,
    events::DesktopEvents,
    on_worker,
};

use super::{CatalogPack, ModpackInstallError, blocking};

/// A newer catalog release alongside the exact installed link checked for it.
#[derive(Clone)]
pub struct PackUpdate {
    pub(super) installed: PackLink,
    provider: Provider,
    release: VersionSummary,
}

impl PackUpdate {
    pub fn version(&self) -> &VersionSummary {
        &self.release
    }

    pub(super) fn catalog(&self) -> CatalogPack {
        CatalogPack {
            provider: self.provider,
            project_id: self.release.project_id.clone(),
            version_id: self.release.id.clone(),
            preselected: None,
        }
    }
}

#[derive(Clone)]
struct Check(ContentInstance);

impl EventPayload for Check {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

pub(super) fn check(
    events: &DesktopEvents,
    data: DataRoot,
    source: ContentInstance,
) -> Reply<Option<PackUpdate>, ModpackInstallError> {
    const CHECK: CallbackOptions =
        CallbackOptions::new("modpack-check-update", 0, Duration::from_secs(30));
    let request = EventEnvelope::new(EventScope::System, EventOrigin::User, Check(source));
    let content = ContentClient::new(events).bind(data.clone());
    events.query(request, CHECK, move |Check(source)| async move {
        let result = blocking(move || {
            let profile = content
                .upgrade_source_profile(&source)
                .map_err(|error| error.to_string())?;
            let installed = super::upgrade::linked_profile(&profile)?.clone();
            on_worker(latest_with_timeout(&data, installed)).map_err(|error| error.to_string())?
        })
        .await?;
        result.map_err(ModpackInstallError::Preparation)
    })
}

async fn latest_with_timeout(
    data: &DataRoot,
    installed: PackLink,
) -> Result<Option<PackUpdate>, String> {
    tokio::time::timeout(Duration::from_secs(25), latest(data, installed))
        .await
        .map_err(|_| "The catalog lookup timed out.".to_owned())?
}

async fn latest(data: &DataRoot, installed: PackLink) -> Result<Option<PackUpdate>, String> {
    let provider = installed
        .project
        .platform()
        .map(Provider::from)
        .ok_or("Invalid pack provider.")?;
    let project_id = installed.project.id().to_owned();
    let mut cursor = None;
    let mut newer = [None, None, None];
    loop {
        let query = Query::Versions {
            project_id: project_id.clone(),
            cursor,
        };
        let Lookup::Versions(page) =
            content_catalog::read_provider(Some(data), provider, query).await?
        else {
            return Err("The catalog returned an unexpected response.".into());
        };
        if let Some(ceiling) = scan_page(&mut newer, page.items, provider, &installed)? {
            return Ok(newer[ceiling].take().map(|release| PackUpdate {
                installed,
                provider,
                release,
            }));
        }
        let Some(next) = page.next else {
            return Err("The installed release could not be found in the catalog.".into());
        };
        cursor = Some(next);
    }
}

fn scan_page(
    newer: &mut [Option<VersionSummary>; 3],
    releases: Vec<VersionSummary>,
    provider: Provider,
    installed: &PackLink,
) -> Result<Option<usize>, String> {
    for release in releases
        .into_iter()
        .filter(|release| release.project_id == installed.project.id())
    {
        if release.id == installed.version.id() {
            return release
                .channel
                .map(rank)
                .map(Some)
                .ok_or_else(|| "The installed release has no catalog channel.".into());
        }
        if let Some(channel) = release.channel.filter(|_| has_archive(provider, &release)) {
            remember(newer, rank(channel), release);
        }
    }
    Ok(None)
}

fn remember(newer: &mut [Option<VersionSummary>; 3], rank: usize, release: VersionSummary) {
    for slot in newer[rank..].iter_mut().filter(|slot| slot.is_none()) {
        *slot = Some(release.clone());
    }
}

fn rank(channel: ReleaseChannel) -> usize {
    match channel {
        ReleaseChannel::Release => 0,
        ReleaseChannel::Beta => 1,
        ReleaseChannel::Alpha => 2,
    }
}

fn has_archive(provider: Provider, release: &VersionSummary) -> bool {
    let extension = match provider {
        Provider::Modrinth => "mrpack",
        Provider::CurseForge => "zip",
    };
    release.files.iter().any(|file| {
        file.has_sha1()
            && file
                .name()
                .rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(extension))
    })
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/modpacks/updates.rs"]
mod tests;
