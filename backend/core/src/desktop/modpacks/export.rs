// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Writing a launcher-managed workspace instance back out as a modpack archive.
//!
//! The caller first reads a [`ModpackExportSnapshot`] after a content refresh,
//! lets the user choose files, then exports exactly that selection. Catalog
//! identity comes from the content index, so neither step reads file bytes to
//! hash them or searches a catalog.

use std::collections::BTreeSet;
use std::num::NonZeroU16;
use std::path::PathBuf;
use std::time::Duration;

use axlauncher_event::{
    CallbackOptions, EventCategory, EventEnvelope, EventOrigin, EventPayload, EventScope,
    LifecyclePhase,
};
use axlauncher_modpack::export as pack_export;
use axlauncher_modpack::export::{ExportFormat, ExportMetadata};
use axlauncher_scheduler_backend::{Cancellation, Reply, SchedulerError};
use axlauncher_storage::DiagnosticDirectory;
use uuid::Uuid;

use super::ModpackClient;
use crate::desktop::content::ContentInstance;
use crate::desktop::{data::DataRoot, events::DesktopEvents, instance_model::Instance};

mod assemble;
mod categories;
mod identify;
mod publish;
mod scan;
mod snapshot;

pub use categories::ExportCategory;
pub use publish::{ModpackExportProgressEvent, ModpackExportStage};
pub use snapshot::{ExportCandidate, ExportGroup, ExportSources, ModpackExportSnapshot};

const EXPORT_QUERY: CallbackOptions =
    CallbackOptions::new("modpack-export", 0, Duration::from_hours(24));
const SNAPSHOT_QUERY: CallbackOptions =
    CallbackOptions::new("modpack-export-snapshot", 0, Duration::from_mins(10));

pub type ModpackExportReply = Reply<ModpackExportResult, ModpackExportError>;
pub type ModpackExportSnapshotReply = Reply<ModpackExportSnapshot, ModpackExportError>;

/// The platform directory an export save dialog starts from.
pub fn default_export_directory() -> Option<PathBuf> {
    axlauncher_storage::user_directory().ok()
}

/// The archive format one export writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModpackExportFormat {
    Modrinth,
    CurseForge,
}

impl From<ModpackExportFormat> for ExportFormat {
    fn from(format: ModpackExportFormat) -> Self {
        match format {
            ModpackExportFormat::Modrinth => Self::Modrinth,
            ModpackExportFormat::CurseForge => Self::CurseForge,
        }
    }
}

/// The display metadata a caller supplies for the written pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModpackExportMetadata {
    pub name: String,
    pub version: String,
    pub summary: Option<String>,
    pub author: Option<String>,
}

impl From<ModpackExportMetadata> for ExportMetadata {
    fn from(metadata: ModpackExportMetadata) -> Self {
        Self {
            name: metadata.name,
            version: metadata.version,
            summary: metadata.summary,
            author: metadata.author,
        }
    }
}

/// One export command from the caller.
#[derive(Clone)]
pub struct ModpackExportRequest {
    data: DataRoot,
    instance: Instance,
    format: ModpackExportFormat,
    metadata: ModpackExportMetadata,
    /// Instance-relative names chosen from a snapshot.
    files: BTreeSet<String>,
    destination: PathBuf,
}

impl ModpackExportRequest {
    pub fn new(
        data: DataRoot,
        instance: Instance,
        format: ModpackExportFormat,
        metadata: ModpackExportMetadata,
        files: impl IntoIterator<Item = String>,
        destination: PathBuf,
    ) -> Self {
        Self {
            data,
            instance,
            format,
            metadata,
            files: files.into_iter().collect(),
            destination,
        }
    }
}

/// What one completed export produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModpackExportResult {
    pub path: PathBuf,
    pub listed: usize,
    pub bundled: usize,
    pub skipped: usize,
    pub bytes: u64,
    pub warnings: Vec<String>,
}

/// Cancels one export and identifies its progress subscription.
pub struct ModpackExportCancellation {
    signal: Cancellation,
    scope: EventScope,
}

impl Default for ModpackExportCancellation {
    fn default() -> Self {
        Self {
            signal: Cancellation::default(),
            scope: EventScope::Installation(Uuid::new_v4()),
        }
    }
}

impl ModpackExportCancellation {
    pub fn scope(&self) -> EventScope {
        self.scope
    }

    pub fn cancel(&self) {
        self.signal.cancel();
    }
}

impl Drop for ModpackExportCancellation {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ModpackExportError {
    #[error(transparent)]
    Scheduler(#[from] SchedulerError),
    #[error("Only launcher-managed workspace instances can be exported as a modpack.")]
    UnsupportedInstance,
    #[error("The instance changed during the export.")]
    InstanceChanged,
    #[error("The export could not be prepared: {0}")]
    Preparation(String),
    #[error("Modrinth download links could not be read: {0}")]
    Catalog(String),
    #[error(transparent)]
    Pack(#[from] pack_export::ExportError),
}

impl ModpackExportError {
    /// The export stopped because the caller cancelled it.
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Self::Pack(pack_export::ExportError::Cancelled))
    }
}

impl ModpackClient {
    /// Lists the files one instance can export, using the last content refresh.
    pub fn export_snapshot(
        &self,
        data: DataRoot,
        instance: Instance,
    ) -> ModpackExportSnapshotReply {
        let scope = EventScope::Installation(Uuid::new_v4());
        let query = EventEnvelope::new(scope, EventOrigin::User, SnapshotQuery(data, instance));
        self.events().query(
            query,
            SNAPSHOT_QUERY,
            |SnapshotQuery(data, instance)| async move {
                super::blocking(move || snapshot::read(&data.0, &instance)).await?
            },
        )
    }

    /// Copies the selected files of one workspace instance into an archive.
    pub fn export(
        &self,
        request: ModpackExportRequest,
        cancellation: &mut ModpackExportCancellation,
    ) -> ModpackExportReply {
        let events = self.events().clone();
        let signal = cancellation.signal.clone();
        let scope = cancellation.scope();
        let query = EventEnvelope::new(scope, EventOrigin::User, ExportCommand(request));
        self.events().query(
            query,
            EXPORT_QUERY,
            move |ExportCommand(request)| async move {
                super::blocking(move || run(&events, &request, &signal, scope)).await?
            },
        )
    }
}

#[derive(Clone)]
struct SnapshotQuery(DataRoot, Instance);

impl EventPayload for SnapshotQuery {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

#[derive(Clone)]
struct ExportCommand(ModpackExportRequest);

impl EventPayload for ExportCommand {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

/// The content view of a workspace instance whose profile is still current.
fn workspace(instance: &Instance) -> Result<ContentInstance, ModpackExportError> {
    let profile_id = instance
        .profile_id()
        .ok_or(ModpackExportError::UnsupportedInstance)?;
    let content = instance
        .content_instance()
        .ok_or(ModpackExportError::UnsupportedInstance)?;
    let current = axlauncher_state::profile::read(content.directory())
        .map_err(|_| ModpackExportError::InstanceChanged)?
        .ok_or(ModpackExportError::InstanceChanged)?;
    if current.id() != profile_id {
        return Err(ModpackExportError::InstanceChanged);
    }
    Ok(content)
}

fn run(
    events: &DesktopEvents,
    request: &ModpackExportRequest,
    signal: &Cancellation,
    scope: EventScope,
) -> Result<ModpackExportResult, ModpackExportError> {
    let content = workspace(&request.instance)?;
    let directory = content.directory().to_path_buf();
    let data = &request.data.0;
    let mut reporter = Reporter::new(events, scope);
    reporter.sample(ModpackExportStage::Scanning, 0, request.files.len());
    let tree = DiagnosticDirectory::open(&directory).map_err(preparation)?;
    let walked = tree.walk().map_err(preparation)?;
    let selection = scan::selected(walked, &request.files);
    let mut warnings = selection_warnings(&selection);
    reporter.sample(ModpackExportStage::Identifying, 0, selection.files.len());
    let identities = assemble::identities(data, &content, &selection.files, &mut warnings);
    let downloads = match request.format {
        ModpackExportFormat::Modrinth => identify::modrinth_files(&identities, signal)?,
        ModpackExportFormat::CurseForge => std::collections::BTreeMap::new(),
    };
    let pack = assemble::pack(
        request,
        &selection.files,
        &identities,
        &downloads,
        &mut warnings,
    )?;
    reporter.sample(ModpackExportStage::Writing, 0, pack.files.len());
    let report = publish::write(
        data,
        &directory,
        &tree,
        request,
        &pack,
        signal,
        &mut |sample| {
            reporter.sample(
                ModpackExportStage::Writing,
                sample.written_files,
                sample.total_files,
            );
        },
    )?;
    reporter.sample(ModpackExportStage::Finishing, 0, 0);
    Ok(ModpackExportResult {
        path: request.destination.clone(),
        listed: report.listed,
        bundled: report.bundled,
        skipped: selection.skipped,
        bytes: report.bytes,
        warnings,
    })
}

fn preparation(error: std::io::Error) -> ModpackExportError {
    ModpackExportError::Preparation(error.to_string())
}

fn selection_warnings(selection: &scan::Selection) -> Vec<String> {
    let notes = [
        (
            selection.skipped,
            "entries were skipped because a pack cannot name them",
        ),
        (
            selection.duplicates,
            "disabled copies were skipped because their enabled file is included",
        ),
        (
            selection.missing,
            "selected files were skipped because they changed or a pack cannot carry them",
        ),
    ];
    notes
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, note)| format!("{count} {note}"))
        .collect()
}

struct Reporter<'a> {
    events: &'a DesktopEvents,
    scope: EventScope,
}

impl<'a> Reporter<'a> {
    fn new(events: &'a DesktopEvents, scope: EventScope) -> Self {
        Self { events, scope }
    }

    fn sample(&mut self, stage: ModpackExportStage, done: usize, total: usize) {
        let sample = ModpackExportProgressEvent { stage, done, total };
        self.events
            .publish(EventEnvelope::new(self.scope, EventOrigin::User, sample));
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/modpacks/export.rs"]
mod tests;
