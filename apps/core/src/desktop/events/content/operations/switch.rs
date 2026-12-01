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
    VersionSummary, enabled_projects, missing_required,
    operations::{DownloadSource, PublishedVersion, published_versions, replacement_name},
};
use axlauncher_state::profile::{self, ContentFileError, ContentFileStamp, ContentReplacement};
use axlauncher_storage::DataDir;
use axlauncher_worker::modrinth::DesktopModrinth;

use crate::desktop::content::{
    ContentError, ProjectRef, SwitchOutcome, SwitchReport, VersionRef,
    adapters::{ModrinthPort, on_remote},
    listing,
};
use crate::desktop::{curseforge::DesktopCurseForge, downloads::for_pack};

use super::{
    ContentInstance, ContentOperation, ContentOperationKind, ContentSelection, DesktopContent,
    OperationError, OperationOutcome,
};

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

impl SwitchReport {
    fn failed(outcome: SwitchOutcome) -> Self {
        Self {
            relative_path: None,
            outcome,
            missing_required: Vec::new(),
        }
    }

    fn terminal(&self) -> OperationOutcome {
        let succeeded = usize::from(matches!(self.outcome, SwitchOutcome::Replaced(_)));
        OperationOutcome::Completed {
            succeeded,
            failed: 1 - succeeded,
        }
    }
}

impl DesktopContent {
    pub fn switch(
        &self,
        instance: &ContentInstance,
        selection: ContentSelection,
        version: VersionRef,
    ) -> Result<ContentOperation<SwitchReport>, OperationError> {
        self.operate(
            instance,
            ContentOperationKind::Switch,
            move |content, instance| content.run_switch(instance, selection, version),
        )
    }

    async fn run_switch(
        self,
        instance: ContentInstance,
        selection: ContentSelection,
        version: VersionRef,
    ) -> Result<(SwitchReport, OperationOutcome), OperationError> {
        let listed = self.list(&instance).await.map_err(operation_error)?;
        let enabled = enabled_projects(&listed.entries);
        let data = self.data.clone();
        let remote_instance = instance.clone();
        let stage =
            on_remote(move || stage_switch(data, remote_instance, selection, version, enabled))
                .await
                .map_err(operation_error)?;
        let report = match stage {
            Ok(staged) => {
                tokio::task::spawn_blocking(move || self.commit_switch(&instance, staged))
                    .await
                    .map_err(|_| OperationError::Runtime)?
            }
            Err(outcome) => SwitchReport::failed(outcome),
        };
        let terminal = report.terminal();
        Ok((report, terminal))
    }

    pub(super) fn commit_switch(
        &self,
        instance: &ContentInstance,
        staged: StagedSwitch,
    ) -> SwitchReport {
        let _hold = match self.tasks.hold_mutation(instance.directory()) {
            Ok(hold) => hold,
            Err(OperationError::Running) => return SwitchReport::failed(SwitchOutcome::InUse),
            Err(error) => return SwitchReport::failed(SwitchOutcome::Failed(error.to_string())),
        };
        let request = ContentReplacement {
            old_relative_path: &staged.old_path,
            expected: staged.stamp,
            staged: &staged.path,
            new_file_name: &staged.new_name,
        };
        match profile::replace_content(&self.data, instance.directory(), &instance.id, request) {
            Ok(result) => {
                seed_version(&self.data, staged.record, staged.source);
                SwitchReport {
                    relative_path: Some(result.relative_path),
                    outcome: SwitchOutcome::Replaced(result.backup),
                    missing_required: staged.missing_required,
                }
            }
            Err(error) => SwitchReport::failed(SwitchOutcome::from_file(error)),
        }
    }
}

pub(super) fn operation_error(error: ContentError) -> OperationError {
    match error {
        ContentError::InstanceChanged => OperationError::InstanceChanged,
        _ => OperationError::Runtime,
    }
}

pub(super) struct Installed {
    project: ProjectRef,
    file_name: Option<String>,
    selection: ContentSelection,
    stamp: ContentFileStamp,
}

impl Installed {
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
            selection,
            stamp,
        })
    }
}

pub(super) struct StagedSwitch {
    _directory: profile::ContentStage,
    path: PathBuf,
    stamp: ContentFileStamp,
    old_path: String,
    new_name: String,
    record: VersionRecord,
    source: DownloadSource,
    missing_required: Vec<ProjectRef>,
}

async fn stage_switch(
    data: DataDir,
    instance: ContentInstance,
    selection: ContentSelection,
    version: VersionRef,
    enabled: BTreeSet<ProjectRef>,
) -> Result<Result<StagedSwitch, SwitchOutcome>, ContentError> {
    listing::read_profile(&instance)?;
    let cache = Cache::read(instance.directory())?;
    let installed = match installed_for_switch(&data, &cache, selection) {
        Ok(installed) => installed,
        Err(outcome) => return Ok(Err(outcome)),
    };
    if version.platform() != installed.project.platform() {
        return Ok(Err(SwitchOutcome::Changed));
    }
    let mut versions = fetch_versions(&data, std::slice::from_ref(&version)).await?;
    let published = match published_for(&mut versions, &version) {
        Ok(published) => published,
        Err(outcome) => return Ok(Err(outcome)),
    };
    let Some(origins) = published.origins() else {
        return Ok(Err(SwitchOutcome::ManualOnly));
    };
    let downloader = for_pack(data.clone(), origins);
    let _lease = downloader.hold();
    Ok(stage_download(
        &data,
        &instance,
        installed,
        published,
        &enabled,
        &downloader,
    )
    .await)
}

pub(super) async fn fetch_versions(
    data: &DataDir,
    versions: &[VersionRef],
) -> Result<BTreeMap<VersionRef, Result<PublishedVersion, String>>, ContentError> {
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
    Ok(result)
}

fn published_for(
    versions: &mut BTreeMap<VersionRef, Result<PublishedVersion, String>>,
    reference: &VersionRef,
) -> Result<PublishedVersion, SwitchOutcome> {
    versions
        .remove(reference)
        .ok_or(SwitchOutcome::Changed)?
        .map_err(SwitchOutcome::Failed)
}

pub(super) async fn stage_download(
    data: &DataDir,
    instance: &ContentInstance,
    installed: Installed,
    published: PublishedVersion,
    enabled: &BTreeSet<ProjectRef>,
    downloader: &impl FileDownloader,
) -> Result<StagedSwitch, SwitchOutcome> {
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
    let old_path = installed.selection.relative_path;
    let (_, old_name) = old_path.split_once('/').ok_or(SwitchOutcome::Changed)?;
    let new_name = replacement_name(old_name, installed.file_name.as_deref(), &file_name);
    let directory = profile::stage_content(data, instance.directory(), &instance.id)
        .map_err(SwitchOutcome::from_file)?;
    let path = directory.path().join(file_name);
    source
        .download(downloader, &path)
        .await
        .map_err(|error| SwitchOutcome::DownloadFailed(error.to_string()))?;
    let missing_required = missing_required(enabled, &VersionSummary::from(&record));
    Ok(StagedSwitch {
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

fn installed_for_switch(
    data: &DataDir,
    cache: &Cache,
    selection: ContentSelection,
) -> Result<Installed, SwitchOutcome> {
    Installed::from_cache(ContentIndex::new(data).session().as_ref(), cache, selection)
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
#[path = "../../../../../../../tests/apps/core/src/desktop/events/content/operations/switch.rs"]
mod tests;
