// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io;
use std::path::Path;
use std::time::SystemTime;

use cap_std::fs::{Dir, Metadata, ReadDir};

use super::{ActiveFiles, LogMetrics, RetentionPolicy};
use crate::log_fs::{FileIdentity, LogRoot, ModuleDir, is_link};
use crate::log_modules::KNOWN_LOG_MODULES;
use crate::log_name::parse_log_file_name;

/// Outcome of one bounded retention sweep.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SweepReport {
    pub scanned: usize,
    pub deleted: usize,
    pub bytes_deleted: u64,
    pub skipped_active: usize,
    pub skipped_locked: usize,
    pub skipped_symlink: usize,
    pub skipped_nested: usize,
    pub skipped_unknown: usize,
    pub skipped_recent: usize,
    pub skipped_future: usize,
    pub skipped_changed: usize,
    pub errors: usize,
    pub root_rejected: bool,
}

impl LogMetrics {
    pub(crate) fn record_sweep(&self, report: &SweepReport) {
        let cleanup = &self.cleanup;
        cleanup.sweeps.inc();
        cleanup.scanned.add(report.scanned as u64);
        cleanup.deleted.add(report.deleted as u64);
        cleanup.bytes_deleted.add(report.bytes_deleted);
        cleanup.errors.add(report.errors as u64);
        cleanup.skipped_active.add(report.skipped_active as u64);
        cleanup.skipped_locked.add(report.skipped_locked as u64);
        cleanup.skipped_symlink.add(report.skipped_symlink as u64);
        cleanup.skipped_nested.add(report.skipped_nested as u64);
        cleanup.skipped_unknown.add(report.skipped_unknown as u64);
        cleanup.skipped_recent.add(report.skipped_recent as u64);
        cleanup.skipped_future.add(report.skipped_future as u64);
        cleanup.skipped_changed.add(report.skipped_changed as u64);
        if report.root_rejected {
            cleanup.root_rejected.inc();
        }
    }
}

/// The rotating position of a long-lived cleaner across bounded sweeps.
#[derive(Default)]
pub(crate) struct SweepCursor {
    modules: BTreeMap<&'static str, ModuleScan>,
}

struct ModuleScan {
    identity: FileIdentity,
    entries: ReadDir,
}

struct SweepState<'a> {
    policy: &'a RetentionPolicy,
    now: SystemTime,
    active: &'a ActiveFiles,
    report: SweepReport,
}

/// Sweeps every allowlisted one-level module directory under `root`.
pub fn sweep_root(
    root: &Path,
    policy: &RetentionPolicy,
    now: SystemTime,
    active: &ActiveFiles,
) -> SweepReport {
    sweep_root_with_cursor(root, policy, now, active, &mut SweepCursor::default())
}

/// Sweeps with a cursor that resumes beyond the previous bounded window.
pub(crate) fn sweep_root_with_cursor(
    root: &Path,
    policy: &RetentionPolicy,
    now: SystemTime,
    active: &ActiveFiles,
    cursor: &mut SweepCursor,
) -> SweepReport {
    let root = match LogRoot::open(root) {
        Ok(Some(root)) => root,
        Ok(None) => return SweepReport::default(),
        Err(_) => {
            return SweepReport {
                root_rejected: true,
                ..SweepReport::default()
            };
        }
    };
    let mut state = SweepState {
        policy,
        now,
        active,
        report: SweepReport::default(),
    };
    for module in KNOWN_LOG_MODULES {
        state.collect(&root, module, cursor);
    }
    state.report
}

impl SweepState<'_> {
    fn collect(&mut self, root: &LogRoot, module: &'static str, cursor: &mut SweepCursor) {
        let previous = cursor.modules.remove(module);
        let directory = match root.open_module(module) {
            Ok(ModuleDir::Directory(directory)) => directory,
            Ok(ModuleDir::Missing) => return,
            Ok(ModuleDir::Redirected) => {
                self.report.skipped_symlink += 1;
                return;
            }
            Err(_) => {
                self.report.errors += 1;
                return;
            }
        };
        let mut scan = match resume_scan(&directory, previous) {
            Ok(scan) => scan,
            Err(_) => {
                self.report.errors += 1;
                return;
            }
        };
        let scanned_before = self.report.scanned;
        let limit = self.policy.max_entries_per_dir;
        for entry in scan.entries.by_ref().take(limit) {
            self.report.scanned += 1;
            match entry {
                Ok(entry) => self.collect_entry(&directory, &entry.file_name()),
                Err(error) => self.record_failure(&error),
            }
        }
        if self.report.scanned - scanned_before == limit {
            cursor.modules.insert(module, scan);
        }
    }

    fn collect_entry(&mut self, directory: &Dir, name: &OsStr) {
        let Some(stamp) = self.validated_entry(directory, name) else {
            return;
        };
        let Ok(age) = self.now.duration_since(stamp.modified) else {
            self.report.skipped_future += 1;
            return;
        };
        if age < self.policy.recent_mtime_guard {
            self.report.skipped_recent += 1;
            return;
        }
        if self.policy.max_age.is_none_or(|max_age| age <= max_age) {
            return;
        }
        match self.active.delete_unless_active(stamp.identity, || {
            remove_if_unchanged(directory, name, stamp)
        }) {
            Ok(Some(true)) => {
                self.report.deleted += 1;
                self.report.bytes_deleted = self.report.bytes_deleted.saturating_add(stamp.length);
            }
            Ok(Some(false)) => self.report.skipped_changed += 1,
            Ok(None) => self.report.skipped_active += 1,
            Err(error) => self.record_failure(&error),
        }
    }

    fn validated_entry(&mut self, directory: &Dir, name: &OsStr) -> Option<EntryStamp> {
        let metadata = match directory.symlink_metadata(name) {
            Ok(metadata) => metadata,
            Err(error) => {
                self.record_failure(&error);
                return None;
            }
        };
        if is_link(&metadata) {
            self.report.skipped_symlink += 1;
            return None;
        }
        if metadata.is_dir() {
            self.report.skipped_nested += 1;
            return None;
        }
        if !metadata.is_file() || name.to_str().and_then(parse_log_file_name).is_none() {
            self.report.skipped_unknown += 1;
            return None;
        }
        match EntryStamp::from_metadata(&metadata) {
            Ok(stamp) => Some(stamp),
            Err(error) => {
                self.record_failure(&error);
                None
            }
        }
    }

    fn record_failure(&mut self, error: &io::Error) {
        if error.kind() == io::ErrorKind::NotFound {
            self.report.skipped_changed += 1;
        } else if is_locked(error) {
            self.report.skipped_locked += 1;
        } else {
            self.report.errors += 1;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct EntryStamp {
    identity: FileIdentity,
    modified: SystemTime,
    length: u64,
}

impl EntryStamp {
    fn from_metadata(metadata: &Metadata) -> io::Result<Self> {
        Ok(Self {
            identity: FileIdentity::from_metadata(metadata),
            modified: metadata.modified()?.into_std(),
            length: metadata.len(),
        })
    }
}

/// Revalidates identity and age metadata immediately before the name-based unlink.
fn remove_if_unchanged(directory: &Dir, name: &OsStr, stamp: EntryStamp) -> io::Result<bool> {
    let current = directory.symlink_metadata(name)?;
    if is_link(&current) || !current.is_file() || EntryStamp::from_metadata(&current)? != stamp {
        return Ok(false);
    }
    directory.remove_file(name)?;
    Ok(true)
}

fn resume_scan(directory: &Dir, previous: Option<ModuleScan>) -> io::Result<ModuleScan> {
    let identity = FileIdentity::from_metadata(&directory.dir_metadata()?);
    if let Some(previous) = previous.filter(|scan| scan.identity == identity) {
        return Ok(previous);
    }
    Ok(ModuleScan {
        identity,
        entries: directory.entries()?,
    })
}

fn is_locked(error: &io::Error) -> bool {
    #[cfg(windows)]
    {
        const ERROR_SHARING_VIOLATION: i32 = 32;
        const ERROR_LOCK_VIOLATION: i32 = 33;
        if matches!(
            error.raw_os_error(),
            Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
        ) {
            return true;
        }
    }
    matches!(
        error.kind(),
        io::ErrorKind::PermissionDenied | io::ErrorKind::ResourceBusy
    )
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/observability/src/cleanup/scan.rs"]
mod tests;
