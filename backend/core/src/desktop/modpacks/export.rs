// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Writing a launcher-managed workspace instance back out as a modpack archive.

use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::time::Duration;

use axlauncher_event::{
    CallbackOptions, EventCategory, EventEnvelope, EventOrigin, EventPayload, EventScope,
    LifecyclePhase,
};
use axlauncher_modpack::export as pack_export;
use axlauncher_modpack::export::{
    CurseForgeIds, ExportFile, ExportFormat, ExportMetadata, ExportPack, ModrinthFile,
};
use axlauncher_scheduler_backend::{Cancellation, Reply, SchedulerError};
use axlauncher_spi::LoaderKind;
use axlauncher_storage::{DataDir, DiagnosticDirectory};
use uuid::Uuid;

use super::ModpackClient;
use crate::desktop::{data::DataRoot, events::DesktopEvents, instance_model::Instance};

mod identify;
mod publish;
mod scan;

pub use publish::{ModpackExportProgressEvent, ModpackExportStage};

use identify::{Hashed, Identity};

const EXPORT_QUERY: CallbackOptions =
    CallbackOptions::new("modpack-export", 0, Duration::from_hours(24));

pub type ModpackExportReply = Reply<ModpackExportResult, ModpackExportError>;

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
    include_player_data: bool,
    destination: PathBuf,
}

impl ModpackExportRequest {
    pub fn new(
        data: DataRoot,
        instance: Instance,
        format: ModpackExportFormat,
        metadata: ModpackExportMetadata,
        destination: PathBuf,
        include_player_data: bool,
    ) -> Self {
        Self {
            data,
            instance,
            format,
            metadata,
            destination,
            include_player_data,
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
    /// Copies one workspace instance into an archive at a caller-chosen path.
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
struct ExportCommand(ModpackExportRequest);

impl EventPayload for ExportCommand {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

fn run(
    events: &DesktopEvents,
    request: &ModpackExportRequest,
    signal: &Cancellation,
    scope: EventScope,
) -> Result<ModpackExportResult, ModpackExportError> {
    let instance = &request.instance;
    if instance.profile_id().is_none() {
        return Err(ModpackExportError::UnsupportedInstance);
    }
    let directory = instance.location().directory().to_path_buf();
    verify_profile(&directory, instance)?;
    let data = request.data.0.clone();
    let mut reporter = Reporter::new(events, scope);
    let tree = DiagnosticDirectory::open(&directory)
        .map_err(|error| ModpackExportError::Preparation(error.to_string()))?;
    let walked = tree
        .walk()
        .map_err(|error| ModpackExportError::Preparation(error.to_string()))?;
    let selection = scan::candidates(walked, request.include_player_data);
    let mut warnings = selection_warnings(&selection);
    let needs = identify::Needs {
        modrinth: request.format == ModpackExportFormat::Modrinth,
        curseforge: request.format == ModpackExportFormat::CurseForge,
    };
    reporter.sample(ModpackExportStage::Scanning, 0, selection.files.len());
    let (hashed, identities, lookup_warnings) =
        identify_files(&data, &directory, &selection, needs, signal, &mut reporter)?;
    warnings.extend(lookup_warnings);
    let pack = assemble(request, &hashed, &identities, &mut warnings)?;
    reporter.sample(ModpackExportStage::Writing, 0, pack.files.len());
    let report = publish::write(
        &data,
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

fn identify_files(
    data: &DataDir,
    directory: &Path,
    selection: &scan::Selection,
    needs: identify::Needs,
    signal: &Cancellation,
    reporter: &mut Reporter<'_>,
) -> Result<(Vec<Hashed>, Vec<Option<Identity>>, Vec<String>), ModpackExportError> {
    let total = selection.files.len();
    let hashed = identify::hash(
        data,
        directory,
        &selection.files,
        needs,
        signal,
        &mut |done| {
            reporter.sample(ModpackExportStage::Hashing, done, total);
        },
    )?;
    reporter.sample(ModpackExportStage::Identifying, total, total);
    let lock = axlauncher_state::profile::read_pack_lock(directory)
        .ok()
        .flatten();
    let (identities, warnings) = identify::resolve(data, needs, lock.as_ref(), &hashed, signal);
    Ok((hashed, identities, warnings))
}

fn selection_warnings(selection: &scan::Selection) -> Vec<String> {
    let mut warnings = Vec::new();
    if selection.skipped > 0 {
        warnings.extend([format!(
            "{} entries were skipped because a pack cannot name them",
            selection.skipped
        )]);
    }
    if selection.duplicates > 0 {
        warnings.extend([format!(
            "{} disabled copies were skipped because their enabled file is included",
            selection.duplicates
        )]);
    }
    warnings
}

fn verify_profile(directory: &Path, instance: &Instance) -> Result<(), ModpackExportError> {
    let current = axlauncher_state::profile::read(directory)
        .map_err(|_| ModpackExportError::InstanceChanged)?
        .ok_or(ModpackExportError::InstanceChanged)?;
    if instance.profile_id() != Some(current.id()) {
        return Err(ModpackExportError::InstanceChanged);
    }
    Ok(())
}

fn assemble(
    request: &ModpackExportRequest,
    files: &[Hashed],
    identities: &[Option<Identity>],
    warnings: &mut Vec<String>,
) -> Result<ExportPack, ModpackExportError> {
    let game = request
        .instance
        .game()
        .ok_or(ModpackExportError::InstanceChanged)?;
    let minecraft = game
        .base()
        .ok_or(ModpackExportError::InstanceChanged)?
        .to_owned();
    let loader = loader(game.loader())?;
    let mut unlisted = 0;
    let mut export_files = Vec::with_capacity(files.len());
    for (index, file) in files.iter().enumerate() {
        let identity = identities.get(index).and_then(Option::as_ref);
        let (modrinth, curseforge) = references(request.format, file, identity);
        if modrinth.is_none() && curseforge.is_none() {
            unlisted += 1;
        }
        export_files.push(ExportFile {
            path: file.path.clone(),
            disabled: file.disabled,
            size: file.size,
            modrinth,
            curseforge,
        });
    }
    if unlisted > 0 {
        warnings.extend([format!(
            "{unlisted} files have no catalog source and were bundled in the override tree"
        )]);
    }
    Ok(ExportPack {
        metadata: request.metadata.clone().into(),
        minecraft,
        loader,
        files: export_files,
    })
}

fn loader(
    loader: Option<&crate::desktop::instance_model::LoaderDescriptor<'_>>,
) -> Result<Option<(LoaderKind, String)>, ModpackExportError> {
    let Some(loader) = loader else {
        return Ok(None);
    };
    let kind = LoaderKind::parse(loader.kind()).ok_or_else(|| {
        ModpackExportError::Preparation(format!("unknown mod loader {:?}", loader.kind()))
    })?;
    let version = loader.build().ok_or_else(|| {
        ModpackExportError::Preparation("the instance records no mod loader version".into())
    })?;
    Ok(Some((kind, version.to_owned())))
}

fn references(
    format: ModpackExportFormat,
    file: &Hashed,
    identity: Option<&Identity>,
) -> (Option<ModrinthFile>, Option<CurseForgeIds>) {
    let Some(identity) = identity else {
        return (None, None);
    };
    match format {
        ModpackExportFormat::Modrinth => {
            let modrinth = identity.modrinth.clone().map(|url| ModrinthFile {
                sha1: file.sha1.as_str().to_owned(),
                sha512: file.sha512.clone(),
                downloads: vec![url],
            });
            (modrinth, None)
        }
        ModpackExportFormat::CurseForge => (None, identity.curseforge),
    }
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
