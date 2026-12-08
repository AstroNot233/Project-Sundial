// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use super::{ContentInstance, ContentSelection, OperationError};
use super::{seed::seed_installed, transfers::StagedModFile};
use crate::desktop::content::{ContentTasks, ProjectRef, SwitchOutcome, VersionRef};
use axlauncher_content_index::{Cache, IndexError, IndexSession, VersionRecord};
use axlauncher_domain::is_portable_directory_name;
use axlauncher_domain::pack::PackLock;
use axlauncher_download_spi::FileDownloader;
use axlauncher_instance_content::{
    VersionSummary, missing_required,
    operations::{DownloadSource, PublishedVersion, replacement_name},
};
use axlauncher_state::profile::{
    ContentFileError, ContentFileStamp, ContentReplacement, ReplacedContent,
};
use axlauncher_storage::DataDir;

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
        pack_lock: Option<&PackLock>,
    ) -> Result<Self, SwitchOutcome> {
        if crate::desktop::events::content::listing::is_pack_owned(
            pack_lock,
            &selection.relative_path,
        ) {
            return Err(SwitchOutcome::PackOwned);
        }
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
    file: StagedModFile,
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
            staged: self.file.path(),
            new_file_name: &self.new_name,
        };
        let files = instance.files(data).map_err(SwitchOutcome::from_file)?;
        let lock = instance
            .read_pack_lock()
            .map_err(|error| SwitchOutcome::Failed(error.to_string()))?;
        if crate::desktop::events::content::listing::is_pack_owned(lock.as_ref(), &self.old_path) {
            return Err(SwitchOutcome::PackOwned);
        }
        let replaced = files.replace(request).map_err(SwitchOutcome::from_file)?;
        seed_installed(data, [(self.record, self.source)]);
        Ok((replaced, self.missing_required))
    }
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
    let file = StagedModFile::download(directory, &file_name, &source, downloader)
        .await
        .map_err(|error| SwitchOutcome::DownloadFailed(error.to_string()))?;
    let missing_required = missing_required(enabled, &VersionSummary::from(&record));
    Ok(StagedReplacement {
        file,
        stamp: installed.stamp,
        old_path,
        new_name,
        record,
        source,
        missing_required,
    })
}

#[cfg(test)]
#[path = "../../../../../../../tests/backend/core/src/desktop/events/content/operations/replacement.rs"]
mod tests;
