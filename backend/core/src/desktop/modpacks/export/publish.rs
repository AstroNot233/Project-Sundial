// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The archive destination and the progress one export reports.

use std::io::{self, Read};
use std::num::NonZeroU16;
use std::path::Path;

use axlauncher_event::{EventCategory, EventPayload, LifecyclePhase};
use axlauncher_modpack::export::{
    ExportError, ExportPack, ExportProgress, ExportReport, FileSource, write as write_archive,
};
use axlauncher_scheduler_backend::Cancellation;
use axlauncher_storage::{AtomicFile, DataDir, DataPath, DiagnosticDirectory};

use super::{ModpackExportError, ModpackExportRequest};

/// One stage an export reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModpackExportStage {
    Scanning,
    /// Reading cached identities and, for Modrinth, the listed downloads.
    Identifying,
    Writing,
    Finishing,
}

/// How far one export stage has progressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModpackExportProgressEvent {
    pub stage: ModpackExportStage,
    pub done: usize,
    pub total: usize,
}

impl EventPayload for ModpackExportProgressEvent {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Progress;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

pub(super) fn write(
    data: &DataDir,
    instance: &Path,
    tree: &DiagnosticDirectory,
    request: &ModpackExportRequest,
    pack: &ExportPack,
    stop: &Cancellation,
    progress: &mut dyn FnMut(ExportProgress),
) -> Result<ExportReport, ModpackExportError> {
    check_destination(data, instance, request.destination.as_path())?;
    let destination = request.destination.as_path();
    let mut staging = AtomicFile::new(destination).map_err(preparation)?;
    let mut source = InstanceSource { tree };
    let cancelled = || stop.is_cancelled();
    let report = write_archive(
        staging.file(),
        request.format.into(),
        pack,
        &mut source,
        &cancelled,
        progress,
    )?;
    if stop.is_cancelled() {
        return Err(ExportError::Cancelled.into());
    }
    staging.commit(destination).map_err(preparation)?;
    Ok(report)
}

fn check_destination(
    data: &DataDir,
    instance: &Path,
    destination: &Path,
) -> Result<(), ModpackExportError> {
    let invalid = || {
        ModpackExportError::Preparation(
            "Choose a destination file outside the launcher data directory and the instance."
                .into(),
        )
    };
    if destination.file_name().is_none() || destination.is_dir() {
        return Err(invalid());
    }
    let parent = destination.parent().ok_or_else(invalid)?;
    if !parent.is_dir() {
        return Err(invalid());
    }
    const MANAGED: [DataPath; 5] = [
        DataPath::Workspace,
        DataPath::Profiles,
        DataPath::Config,
        DataPath::Cache,
        DataPath::Temp,
    ];
    let managed = MANAGED
        .iter()
        .any(|path| destination.starts_with(data.path(*path)));
    if managed || destination.starts_with(instance) {
        return Err(invalid());
    }
    Ok(())
}

fn preparation(error: io::Error) -> ModpackExportError {
    ModpackExportError::Preparation(error.to_string())
}

struct InstanceSource<'a> {
    tree: &'a DiagnosticDirectory,
}

impl FileSource for InstanceSource<'_> {
    fn open(&mut self, path: &str) -> io::Result<Box<dyn Read + '_>> {
        Ok(Box::new(self.tree.file(Path::new(path))?))
    }
}
