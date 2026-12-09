// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_spi::GameTermination;
use axlauncher_spi::LaunchCommand;
use axlauncher_spi::game::{ConsoleRecord, RunArtifacts};
use axlauncher_storage::{AtomicFile, GameDir, ManagedFile};
use std::{
    collections::VecDeque,
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

pub(crate) fn collect(
    command: &LaunchCommand,
    pid: u32,
    started: SystemTime,
    termination: GameTermination,
    console: &mut VecDeque<ConsoleRecord>,
    report: Option<&Path>,
    console_log: &Path,
) -> Option<RunArtifacts> {
    if !matches!(
        termination,
        GameTermination::StartupFailed(_) | GameTermination::Crashed(_)
    ) {
        return None;
    }
    let root = &command.working_directory;
    let crash_report = crash_report(root, report, started);
    Some(RunArtifacts {
        console: console.drain(..).collect(),
        crash_report,
        jvm_fatal_error: current_file(
            root,
            &ManagedFile::JvmFatalErrorLog { pid }.path(root),
            started,
        ),
        latest_log: current_file(root, &ManagedFile::InstanceLatestLog.path(root), started),
        debug_log: current_file(root, &ManagedFile::InstanceDebugLog.path(root), started),
        console_log: console_log.to_path_buf(),
        pid,
        started,
    })
}

fn crash_report(root: &Path, marker: Option<&Path>, started: SystemTime) -> Option<PathBuf> {
    let reports = ManagedFile::InstanceCrashReports
        .path(root)
        .canonicalize()
        .ok()?;
    if !reports.starts_with(root.canonicalize().ok()?) {
        return None;
    }
    match marker {
        Some(path) => current_file(&reports, &root.join(path), started),
        None => newest_report(&reports, started),
    }
}

fn current_file(root: &Path, path: &Path, started: SystemTime) -> Option<PathBuf> {
    let root = root.canonicalize().ok()?;
    let path = path.canonicalize().ok()?;
    let metadata = path.metadata().ok()?;
    (path.starts_with(root) && metadata.is_file() && metadata.modified().ok()? >= started)
        .then_some(path)
}

fn newest_report(directory: &Path, started: SystemTime) -> Option<PathBuf> {
    fs::read_dir(directory)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| current_file(directory, &entry.path(), started))
        .max_by_key(|path| {
            path.metadata()
                .and_then(|metadata| metadata.modified())
                .ok()
        })
}

/// A byte-bounded tail from a run-selected artifact.
pub fn read_tail(path: &Path, limit: usize) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let length = file.metadata()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(limit as u64)))?;
    let mut bytes = Vec::new();
    file.take(limit as u64).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Reads the header and exception of a run-selected report within the byte limit.
pub fn read_report(path: &Path, limit: usize) -> io::Result<String> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit as u64)
        .read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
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
