// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};

use axlauncher_content_index::{Cache, ContentIndex, IndexError, IndexSession};
use axlauncher_download_spi::{FileDownloader, PackOrigins};
use axlauncher_instance_content::{enabled_projects, operations::PublishedVersion};
use axlauncher_storage::DataDir;
use futures::{StreamExt, stream};

use crate::desktop::content::{
    ContentEntry, ContentError, ProjectRef, SwitchOutcome, UpdateState, UpgradeItem, UpgradeReport,
    VersionRef, adapters::on_remote,
};
use crate::desktop::downloads::for_pack;

use super::super::versions::fetch_versions;

use super::{
    ContentInstance, ContentOperation, ContentOperationKind, ContentSelection, DesktopContent,
    OperationError, OperationOutcome, operation_error,
    replacement::{Installed, StagedReplacement, stage_download},
};

const DOWNLOAD_CONCURRENCY: usize = 4;

impl DesktopContent {
    pub fn upgrade(
        &self,
        instance: &ContentInstance,
        items: Vec<ContentSelection>,
    ) -> Result<ContentOperation<UpgradeReport>, OperationError> {
        self.operate(
            instance,
            ContentOperationKind::Upgrade,
            move |content, instance| content.run_upgrade(instance, items),
        )
    }

    async fn run_upgrade(
        self,
        instance: ContentInstance,
        items: Vec<ContentSelection>,
    ) -> Result<(UpgradeReport, OperationOutcome), OperationError> {
        let listed = self.list(&instance).await.map_err(operation_error)?;
        let data = self.data.clone();
        let remote_instance = instance.clone();
        let staged = on_remote(move || prepare(data, remote_instance, items, listed.entries))
            .await
            .map_err(operation_error)?;
        tokio::task::spawn_blocking(move || self.commit_upgrade(&instance, staged))
            .await
            .map_err(|_| OperationError::Runtime)
    }

    fn commit_upgrade(
        &self,
        instance: &ContentInstance,
        staged: Vec<StagedItem>,
    ) -> (UpgradeReport, OperationOutcome) {
        let mut required = BTreeSet::new();
        let mut succeeded = 0;
        let mut items = Vec::with_capacity(staged.len());
        for item in staged {
            let outcome = self.commit_upgrade_item(instance, item.result, &mut required);
            succeeded += usize::from(matches!(outcome, SwitchOutcome::Replaced(_)));
            items.push(UpgradeItem {
                relative_path: item.path,
                outcome,
            });
        }
        let failed = items.len() - succeeded;
        (
            UpgradeReport {
                items,
                missing_required: required.into_iter().collect(),
            },
            OperationOutcome::Completed { succeeded, failed },
        )
    }

    fn commit_upgrade_item(
        &self,
        instance: &ContentInstance,
        item: Result<StagedReplacement, SwitchOutcome>,
        required: &mut BTreeSet<ProjectRef>,
    ) -> SwitchOutcome {
        match item.and_then(|staged| staged.commit(&self.data, &self.tasks, instance)) {
            Ok((replaced, missing_required)) => {
                required.extend(missing_required);
                SwitchOutcome::Replaced(replaced.backup)
            }
            Err(outcome) => outcome,
        }
    }
}

struct SelectedItem {
    path: String,
    plan: Result<(Installed, VersionRef), SwitchOutcome>,
}

struct StagedItem {
    path: String,
    result: Result<StagedReplacement, SwitchOutcome>,
}

async fn prepare(
    data: DataDir,
    instance: ContentInstance,
    items: Vec<ContentSelection>,
    entries: Vec<ContentEntry>,
) -> Result<Vec<StagedItem>, ContentError> {
    super::super::listing::read_profile(&instance)?;
    let cache = Cache::read(instance.directory())?;
    let selected = select_upgrades(&data, &cache, items, &entries);
    let references: Vec<_> = selected
        .iter()
        .filter_map(|item| Some(item.plan.as_ref().ok()?.1.clone()))
        .collect();
    let versions = fetch_versions(&data, &references).await;
    let enabled = enabled_projects(&entries);
    let modern = for_pack(data.clone(), PackOrigins::Modrinth);
    let forge = for_pack(data.clone(), PackOrigins::CurseForge);
    let _lease = modern.hold();
    Ok(stage_batch(
        &data,
        &instance,
        &enabled,
        selected,
        &versions,
        [&modern, &forge],
    )
    .await)
}

fn select_upgrades(
    data: &DataDir,
    cache: &Cache,
    items: Vec<ContentSelection>,
    entries: &[ContentEntry],
) -> Vec<SelectedItem> {
    let index = ContentIndex::new(data);
    let session = index.session();
    let entries_by_path: BTreeMap<_, _> = entries
        .iter()
        .map(|entry| (entry.relative_path.as_str(), entry))
        .collect();
    items
        .into_iter()
        .map(|selection| SelectedItem {
            path: selection.relative_path.clone(),
            plan: select_upgrade(session.as_ref(), cache, &entries_by_path, selection),
        })
        .collect()
}

fn select_upgrade(
    session: Result<&IndexSession<'_>, &IndexError>,
    cache: &Cache,
    entries: &BTreeMap<&str, &ContentEntry>,
    selection: ContentSelection,
) -> Result<(Installed, VersionRef), SwitchOutcome> {
    let entry = entries
        .get(selection.relative_path.as_str())
        .ok_or(SwitchOutcome::Changed)?;
    let UpdateState::Available { version, .. } = entry.catalog_details().update else {
        return Err(SwitchOutcome::Changed);
    };
    let installed = Installed::from_cache(session, cache, selection)?;
    Ok((installed, version.reference.clone()))
}

async fn stage_batch(
    data: &DataDir,
    instance: &ContentInstance,
    enabled: &BTreeSet<ProjectRef>,
    selections: Vec<SelectedItem>,
    versions: &BTreeMap<VersionRef, Result<PublishedVersion, String>>,
    downloaders: [&impl FileDownloader; 2],
) -> Vec<StagedItem> {
    let jobs = stream::iter(selections.into_iter().enumerate()).map(|(index, item)| async move {
        let result = stage_one(data, instance, enabled, item.plan, versions, downloaders).await;
        (
            index,
            StagedItem {
                path: item.path,
                result,
            },
        )
    });
    let mut staged = jobs
        .buffer_unordered(DOWNLOAD_CONCURRENCY)
        .collect::<Vec<_>>()
        .await;
    staged.sort_unstable_by_key(|(index, _)| *index);
    staged.into_iter().map(|(_, item)| item).collect()
}

async fn stage_one(
    data: &DataDir,
    instance: &ContentInstance,
    enabled: &BTreeSet<ProjectRef>,
    plan: Result<(Installed, VersionRef), SwitchOutcome>,
    versions: &BTreeMap<VersionRef, Result<PublishedVersion, String>>,
    [modern, forge]: [&impl FileDownloader; 2],
) -> Result<StagedReplacement, SwitchOutcome> {
    let (installed, reference) = plan?;
    let published = versions
        .get(&reference)
        .ok_or(SwitchOutcome::Changed)?
        .as_ref()
        .map_err(|error| SwitchOutcome::Failed(error.clone()))?;
    let downloader = match published.origins() {
        Some(PackOrigins::Modrinth) => modern,
        Some(PackOrigins::CurseForge) => forge,
        _ => return Err(SwitchOutcome::ManualOnly),
    };
    stage_download(
        data,
        instance,
        installed,
        published.clone(),
        enabled,
        downloader,
    )
    .await
}

#[cfg(test)]
#[path = "../../../../../../../tests/apps/core/src/desktop/events/content/operations/upgrade.rs"]
mod tests;
