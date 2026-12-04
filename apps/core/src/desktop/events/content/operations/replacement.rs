// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use axlauncher_content_index::{
    Cache, ContentIndex, IndexError, IndexSession, Lookup, Platform, VersionRecord,
};
use axlauncher_domain::is_portable_directory_name;
use axlauncher_download_spi::FileDownloader;
use axlauncher_instance_content::{
    VersionSummary, missing_required,
    operations::{DownloadSource, PublishedVersion, published_versions, replacement_name},
};
use axlauncher_state::profile::{
    self, ContentFileError, ContentFileStamp, ContentReplacement, ReplacedContent,
};
use axlauncher_storage::DataDir;
use axlauncher_worker::modrinth::DesktopModrinth;

use crate::desktop::{content::adapters::ModrinthPort, curseforge::DesktopCurseForge};

use super::{ContentInstance, ContentSelection, OperationError};
use crate::desktop::content::{ContentTasks, ProjectRef, SwitchOutcome, VersionRef};

impl SwitchOutcome {
    fn from_file(error: ContentFileError) -> Self {
        match error {
            ContentFileError::Changed | ContentFileError::InstanceChanged => Self::Changed,
            ContentFileError::InUse => Self::InUse,
            ContentFileError::TargetExists => Self::TargetExists,
            error => Self::Failed(error.to_string()),
        }
    }
}

pub(super) struct Installed {
    project: ProjectRef,
    file_name: Option<String>,
    path: String,
    stamp: ContentFileStamp,
}

impl Installed {
    pub(super) fn uses_platform_of(&self, version: &VersionRef) -> bool {
        self.project.platform() == version.platform()
    }

    pub(super) fn from_cache(
        session: Result<&IndexSession<'_>, &IndexError>,
        cache: &Cache,
        selection: ContentSelection,
    ) -> Result<Self, SwitchOutcome> {
        let stamp = selection.stamp(cache).ok_or(SwitchOutcome::Changed)?;
        let sha1 = selection.sha1.as_ref().ok_or(SwitchOutcome::Changed)?;
        let record = session
            .map_err(|error| SwitchOutcome::Failed(error.to_string()))?
            .installed_matches(std::slice::from_ref(sha1))
            .map_err(|error| SwitchOutcome::Failed(error.to_string()))?
            .pop()
            .flatten()
            .ok_or(SwitchOutcome::Changed)?;
        Ok(Self {
            project: record.project,
            file_name: record.file_name,
            path: selection.relative_path,
            stamp,
        })
    }
}

pub(super) struct StagedReplacement {
    _directory: profile::ContentStage,
    path: PathBuf,
    stamp: ContentFileStamp,
    old_path: String,
    new_name: String,
    record: VersionRecord,
    source: DownloadSource,
    missing_required: Vec<ProjectRef>,
}

impl StagedReplacement {
    pub(super) fn commit(
        self,
        data: &DataDir,
        tasks: &ContentTasks,
        instance: &ContentInstance,
    ) -> Result<(ReplacedContent, Vec<ProjectRef>), SwitchOutcome> {
        let _hold =
            tasks
                .hold_mutation(instance.game_directory())
                .map_err(|error| match error {
                    OperationError::Running => SwitchOutcome::InUse,
                    error => SwitchOutcome::Failed(error.to_string()),
                })?;
        let request = ContentReplacement {
            old_relative_path: &self.old_path,
            expected: self.stamp,
            staged: &self.path,
            new_file_name: &self.new_name,
        };
        let replaced = instance
            .files(data)
            .and_then(|files| files.replace(request))
            .map_err(SwitchOutcome::from_file)?;
        seed_version(data, self.record, self.source);
        Ok((replaced, self.missing_required))
    }
}

pub(super) async fn fetch_versions(
    data: &DataDir,
    versions: &[VersionRef],
) -> BTreeMap<VersionRef, Result<PublishedVersion, String>> {
    let references: BTreeSet<_> = versions.iter().cloned().collect();
    let modern = references
        .iter()
        .any(|version| version.platform() == Some(Platform::Modrinth))
        .then(|| DesktopModrinth::new(data.clone()))
        .transpose();
    let client = modern.as_ref().ok().and_then(Option::as_ref);
    let _lease = client.map(DesktopModrinth::hold);
    let port = client.map(ModrinthPort);
    let mut result = published_versions(port.as_ref(), &DesktopCurseForge, &references).await;
    if let Err(error) = &modern {
        for (_, value) in result
            .iter_mut()
            .filter(|(reference, _)| reference.platform() == Some(Platform::Modrinth))
        {
            *value = Err(error.to_string());
        }
    }
    result
}

pub(super) async fn stage_download(
    data: &DataDir,
    instance: &ContentInstance,
    installed: Installed,
    published: PublishedVersion,
    enabled: &BTreeSet<ProjectRef>,
    downloader: &impl FileDownloader,
) -> Result<StagedReplacement, SwitchOutcome> {
    if !published.belongs_to(&installed.project) {
        return Err(SwitchOutcome::Changed);
    }
    let PublishedVersion {
        record,
        file_name,
        download,
    } = published;
    let source = download.ok_or(SwitchOutcome::ManualOnly)?;
    if !is_portable_directory_name(&file_name) {
        return Err(SwitchOutcome::ManualOnly);
    }
    let old_path = installed.path;
    let (_, old_name) = old_path.split_once('/').ok_or(SwitchOutcome::Changed)?;
    let new_name = replacement_name(old_name, installed.file_name.as_deref(), &file_name);
    let directory = instance
        .files(data)
        .and_then(|files| files.stage())
        .map_err(SwitchOutcome::from_file)?;
    let path = directory.path().join(file_name);
    source
        .download(downloader, &path)
        .await
        .map_err(|error| SwitchOutcome::DownloadFailed(error.to_string()))?;
    let missing_required = missing_required(enabled, &VersionSummary::from(&record));
    Ok(StagedReplacement {
        _directory: directory,
        path,
        stamp: installed.stamp,
        old_path,
        new_name,
        record,
        source,
        missing_required,
    })
}

fn seed_version(data: &DataDir, record: VersionRecord, source: DownloadSource) {
    let lookup = source.verified_sha1().and_then(|sha1| {
        Some(Lookup {
            sha1,
            platform: record.reference.platform()?,
            version: Some(record.reference.clone()),
        })
    });
    let _ = ContentIndex::new(data)
        .session()
        .and_then(|session| session.store(&[record], &[], lookup.as_slice(), &[]));
}

#[cfg(test)]
#[path = "../../../../../../../tests/apps/core/src/desktop/events/content/operations/replacement.rs"]
mod tests;
