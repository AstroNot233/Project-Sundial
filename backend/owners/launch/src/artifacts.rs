// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_spi::game::GameTermination;
use axlauncher_spi::game::{ConsoleRecord, RunArtifacts};
use axlauncher_storage::{AtomicFile, DiagnosticDirectory, GameDir, ManagedFile};
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
    time::SystemTime,
};

const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;

pub(crate) struct ArtifactReader<'a> {
    path: &'a Path,
    directory: DiagnosticDirectory,
}

impl<'a> ArtifactReader<'a> {
    pub(crate) fn open(path: &'a Path) -> io::Result<Self> {
        Ok(Self {
            path,
            directory: DiagnosticDirectory::open(path)?,
        })
    }

    fn crash_report(&self, marker: Option<&Path>, started: SystemTime) -> Option<File> {
        let relative = ManagedFile::InstanceCrashReports.relative_path();
        let reports = self.directory.directory(&relative).ok()?;
        if let Some(path) = marker {
            let path = path.strip_prefix(self.path).unwrap_or(path);
            let path = path.strip_prefix(relative).ok()?;
            return current_file(&reports, path, started).map(|(_, file)| file);
        }
        reports
            .names()
            .ok()?
            .filter_map(Result::ok)
            .filter_map(|name| current_file(&reports, Path::new(&name), started))
            .max_by_key(|(modified, _)| *modified)
            .map(|(_, file)| file)
    }

    fn managed_log(
        &self,
        kind: ManagedFile<'_>,
        started: SystemTime,
        tail: bool,
    ) -> Option<String> {
        let path = kind.relative_path();
        let (_, file) = current_file(&self.directory, &path, started)?;
        read_log(file, tail)
    }
}

pub(crate) fn collect(
    reader: Option<&ArtifactReader<'_>>,
    pid: u32,
    started: SystemTime,
    termination: GameTermination,
    console: &mut VecDeque<ConsoleRecord>,
    report: Option<&Path>,
) -> Option<RunArtifacts> {
    if !matches!(
        termination,
        GameTermination::StartupFailed(_) | GameTermination::Crashed(_)
    ) {
        return None;
    }
    Some(RunArtifacts {
        console: console.drain(..).collect(),
        crash_report: reader
            .and_then(|reader| reader.crash_report(report, started))
            .and_then(|file| read_log(file, false)),
        jvm_fatal_error: reader.and_then(|reader| {
            reader.managed_log(ManagedFile::JvmFatalErrorLog { pid }, started, false)
        }),
        latest_log: reader
            .and_then(|reader| reader.managed_log(ManagedFile::InstanceLatestLog, started, true)),
        debug_log: reader
            .and_then(|reader| reader.managed_log(ManagedFile::InstanceDebugLog, started, true)),
        started,
    })
}

fn current_file(
    directory: &DiagnosticDirectory,
    path: &Path,
    started: SystemTime,
) -> Option<(SystemTime, File)> {
    let file = directory.file(path).ok()?;
    let modified = file
        .metadata()
        .and_then(|metadata| metadata.modified())
        .ok()?;
    (modified >= started).then_some((modified, file))
}

fn read_log(mut file: File, tail: bool) -> Option<String> {
    if tail {
        let length = file.metadata().ok()?.len();
        file.seek(SeekFrom::Start(length.saturating_sub(MAX_LOG_BYTES)))
            .ok()?;
    }
    let mut bytes = Vec::new();
    match file.take(MAX_LOG_BYTES).read_to_end(&mut bytes) {
        Ok(_) => Some(String::from_utf8_lossy(&bytes).into_owned()),
        Err(error) => {
            tracing::warn!(%error, "Could not read a selected diagnostic log");
            None
        }
    }
}

pub struct BundleEntry {
    pub name: String,
    pub content: String,
}

/// Atomically publishes one complete diagnostic ZIP.
pub fn write_bundle(destination: &Path, entries: &[BundleEntry]) -> io::Result<()> {
    let mut staging = AtomicFile::new(destination)?;
    let mut archive = zip::ZipWriter::new(staging.file());
    for entry in entries {
        if entry.name.starts_with('/')
            || entry.name.contains(['\\', ':'])
            || entry
                .name
                .split('/')
                .any(|part| matches!(part, ".." | "." | ""))
        {
            return Err(io::Error::other("invalid diagnostic entry name"));
        }
        archive
            .start_file(
                &entry.name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated),
            )
            .map_err(io::Error::other)?;
        archive.write_all(entry.content.as_bytes())?;
    }
    archive.finish().map_err(io::Error::other)?.sync_all()?;
    staging.commit(destination)
}

pub fn version_documents(
    game: &GameDir,
    id: &str,
) -> Result<Vec<(String, String)>, crate::chain::ChainError> {
    crate::chain::documents(game, id)
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/launch/src/artifacts.rs"]
mod tests;
