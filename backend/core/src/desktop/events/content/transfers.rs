// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Verified staging shared by mod version switches and upgrade workflows.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use axlauncher_content_index::VersionRecord;
use axlauncher_download_spi::{DEFAULT_CONCURRENCY, DownloadFailure, FileDownloader, PackOrigins};
use axlauncher_instance_content::operations::{DownloadSource, PublishedVersion};
use axlauncher_state::profile::{self, ContentStage, StagedProfile};
use axlauncher_storage::DataDir;
use futures::{StreamExt, stream};

use crate::desktop::downloads::{StageKind, TaskStages};

use super::{
    InstanceUpgradeMod, InstanceUpgradeModAction, VersionRef, seed::seed_installed,
    versions::fetch_versions,
};

pub(super) struct StagedModFile {
    _directory: ContentStage,
    path: PathBuf,
}

impl StagedModFile {
    pub(super) async fn download(
        directory: ContentStage,
        name: &str,
        source: &DownloadSource,
        downloader: &impl FileDownloader,
    ) -> Result<Self, DownloadFailure> {
        let path = directory.path().join(name);
        source.download(downloader, &path).await?;
        Ok(Self {
            _directory: directory,
            path,
        })
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

pub(super) fn mod_downloader<D>([modern, forge]: [&D; 2], origins: PackOrigins) -> Option<&D> {
    match origins {
        PackOrigins::Modrinth => Some(modern),
        PackOrigins::CurseForge => Some(forge),
        PackOrigins::None => None,
    }
}

pub(super) async fn stage_in_selection_order<T, R, F: Future<Output = R>>(
    items: impl IntoIterator<Item = T>,
    mut stage: impl FnMut(T) -> F,
) -> Vec<R> {
    let jobs = stream::iter(items.into_iter().enumerate()).map(|(index, item)| {
        let work = stage(item);
        async move { (index, work.await) }
    });
    let mut staged: Vec<_> = jobs.buffer_unordered(DEFAULT_CONCURRENCY).collect().await;
    staged.sort_unstable_by_key(|(index, _)| *index);
    staged.into_iter().map(|(_, result)| result).collect()
}

/// Prepares the selected files in staging. Errors leave the source intact.
pub(in crate::desktop) async fn apply_upgrade_mods(
    data: &DataDir,
    staged: &StagedProfile,
    mods: &[InstanceUpgradeMod],
    stages: &TaskStages,
) -> Result<(), String> {
    let references: Vec<_> = mods
        .iter()
        .filter_map(InstanceUpgradeMod::replacement)
        .map(|candidate| candidate.reference.clone())
        .collect();
    let stage = stages.stage(StageKind::ContentFiles);
    stage.start();
    stage.set_expected(references.len(), 0);
    let cancel = stages.cancellation();
    let versions = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err("Upgrade cancelled.".into()),
        result = fetch_versions(data, &references) => result,
    };
    let modern = stage
        .pack_downloader(data, PackOrigins::Modrinth)
        .with_cancellation(cancel.clone());
    let forge = stage
        .pack_downloader(data, PackOrigins::CurseForge)
        .with_cancellation(cancel.clone());
    let _lease = modern.hold();
    apply_mod_changes(staged, mods, &versions, [&modern, &forge]).await?;
    seed_installed(
        data,
        versions.into_values().filter_map(|version| {
            let published = version.ok()?;
            Some((published.record, published.download?))
        }),
    );
    stage.done();
    Ok(())
}

async fn apply_mod_changes(
    staged: &StagedProfile,
    mods: &[InstanceUpgradeMod],
    versions: &BTreeMap<VersionRef, Result<PublishedVersion, String>>,
    downloaders: [&impl FileDownloader; 2],
) -> Result<(), String> {
    let replacements = stage_in_selection_order(mods, |item| {
        prepare_replacement(staged, item, versions, downloaders)
    })
    .await
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    for (item, replacement) in mods.iter().zip(replacements) {
        if let Some((name, file)) = replacement {
            staged
                .replace_upgrade_mod(item.path(), &name, file.path())
                .map_err(|error| error.to_string())?;
        } else if matches!(item.action(), InstanceUpgradeModAction::Disable(_)) {
            staged
                .disable_upgrade_mod(item.path())
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

async fn prepare_replacement(
    staged: &StagedProfile,
    item: &InstanceUpgradeMod,
    versions: &BTreeMap<VersionRef, Result<PublishedVersion, String>>,
    downloaders: [&impl FileDownloader; 2],
) -> Result<Option<(String, StagedModFile)>, String> {
    let Some(candidate) = item.replacement() else {
        return Ok(None);
    };
    let published = replacement(versions, candidate)?;
    let name = item
        .replacement_file_name(&published.file_name)
        .filter(|name| profile::ContentDestination::Mods.accepts(name))
        .ok_or_else(|| format!("Invalid replacement filename for {}.", candidate.label))?;
    let source = published
        .download
        .as_ref()
        .ok_or_else(|| format!("No verified download for {}.", candidate.label))?;
    let downloader = mod_downloader(downloaders, source.origins)
        .ok_or_else(|| format!("No supported download source for {}.", candidate.label))?;
    let directory = staged
        .stage_upgrade_download()
        .map_err(|error| error.to_string())?;
    let file = StagedModFile::download(directory, &published.file_name, source, downloader)
        .await
        .map_err(|error| error.to_string())?;
    Ok(Some((name, file)))
}

fn replacement<'a>(
    versions: &'a BTreeMap<VersionRef, Result<PublishedVersion, String>>,
    candidate: &VersionRecord,
) -> Result<&'a PublishedVersion, String> {
    let published = versions
        .get(&candidate.reference)
        .ok_or_else(|| format!("The provider did not return {}.", candidate.label))?
        .as_ref()
        .map_err(Clone::clone)?;
    if !published.belongs_to(&candidate.project)
        || !profile::ContentDestination::Mods.accepts(&published.file_name)
    {
        return Err(format!(
            "The provider returned an invalid mod file for {}.",
            candidate.label
        ));
    }
    Ok(published)
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/core/src/desktop/events/content/transfers.rs"]
mod tests;
