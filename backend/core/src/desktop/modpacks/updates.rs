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
use jiff::Timestamp;

use crate::desktop::{
    content::{ContentClient, ContentInstance},
    content_catalog::{self, Lookup, Provider, Query, ReleaseChannel, VersionSummary},
    data::DataRoot,
    events::DesktopEvents,
    on_worker,
};

use super::{CatalogPack, ModpackInstallError, blocking, catalog::has_archive};

/// A newer catalog release alongside the exact installed link checked for it.
#[derive(Clone)]
pub struct PackUpdate {
    pub(super) installed: PackLink,
    provider: Provider,
    release: VersionSummary,
}

impl PackUpdate {
    pub fn matches_installation(&self, installed: &PackLink) -> bool {
        &self.installed == installed
    }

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
            let installed = super::upgrade::live_link(&content, &data.0, &source)
                .map_err(|error| error.to_string())?;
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
    let mut releases = Releases::default();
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
        releases.scan(page.items, provider, &installed)?;
        let Some(next) = page.next else {
            break;
        };
        cursor = Some(next);
    }
    let release = releases.newer()?;
    Ok(release.map(|release| PackUpdate {
        installed,
        provider,
        release,
    }))
}

#[derive(Default)]
struct Releases {
    installed: Option<(usize, Timestamp)>,
    newest: [Option<(Timestamp, VersionSummary)>; 3],
}

impl Releases {
    fn scan(
        &mut self,
        releases: Vec<VersionSummary>,
        provider: Provider,
        installed: &PackLink,
    ) -> Result<(), String> {
        releases
            .into_iter()
            .filter(|release| release.project_id == installed.project.id())
            .try_for_each(|release| self.record(release, provider, installed.version.id()))
    }

    fn record(
        &mut self,
        release: VersionSummary,
        provider: Provider,
        installed: &str,
    ) -> Result<(), String> {
        let date = release.date.as_deref().and_then(|date| date.parse().ok());
        let dated = release.channel.map(rank).zip(date);
        if release.id == installed {
            self.installed =
                Some(dated.ok_or("The installed release has no valid catalog date or channel.")?);
        } else if let Some((channel, date)) = dated.filter(|_| has_archive(provider, &release)) {
            self.remember(channel, date, release);
        }
        Ok(())
    }

    fn remember(&mut self, channel: usize, date: Timestamp, release: VersionSummary) {
        let slot = &mut self.newest[channel];
        if slot
            .as_ref()
            .is_none_or(|(current, entry)| (date, &release.id) > (*current, &entry.id))
        {
            *slot = Some((date, release));
        }
    }

    fn newer(self) -> Result<Option<VersionSummary>, String> {
        let (ceiling, installed) = self
            .installed
            .ok_or("The installed release could not be found in the catalog.")?;
        Ok(self
            .newest
            .into_iter()
            .take(ceiling + 1)
            .flatten()
            .filter(|(date, _)| *date > installed)
            .max_by(|(left, a), (right, b)| (left, &a.id).cmp(&(right, &b.id)))
            .map(|(_, release)| release))
    }
}

fn rank(channel: ReleaseChannel) -> usize {
    match channel {
        ReleaseChannel::Release => 0,
        ReleaseChannel::Beta => 1,
        ReleaseChannel::Alpha => 2,
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/modpacks/updates.rs"]
mod tests;
