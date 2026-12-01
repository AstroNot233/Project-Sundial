// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::time::SystemTime;

use cap_std::fs::DirEntry;
use jiff::civil::Date;

use super::{ActiveFiles, RetentionPolicy};
use crate::log_fs::{LogRoot, ModuleDir};
use crate::log_modules::{KNOWN_LOG_MODULES, valid_worker_kind};

const LOG_SUFFIX: &str = ".log";
const MAIN_PREFIX: &str = "main";
const WORKER_PREFIX: &str = "worker-";
const DATE_LENGTH: usize = 10;
const SEPARATOR_LENGTH: usize = 1;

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
    pub errors: usize,
    pub root_rejected: bool,
}

/// The rotating position of a long-lived cleaner across bounded sweeps.
#[derive(Default)]
pub(crate) struct SweepCursor {
    after: BTreeMap<&'static str, OsString>,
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
    state.finish()
}

impl SweepState<'_> {
    fn finish(self) -> SweepReport {
        self.report
    }

    fn collect(&mut self, root: &LogRoot, module: &'static str, cursor: &mut SweepCursor) {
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
        let read_dir = match directory.entries() {
            Ok(read_dir) => read_dir,
            Err(_) => {
                self.report.errors += 1;
                return;
            }
        };
        let (mut entries, errors) = read_entries(read_dir);
        self.report.errors += errors;
        entries.sort_by_key(DirEntry::file_name);
        let Some(last) = rotate_window(module, &entries, cursor, self.policy.max_entries_per_dir)
        else {
            return;
        };
        for index in 0..last.count {
            let entry = &entries[(last.start + index) % entries.len()];
            self.report.scanned += 1;
            self.collect_entry(root, module, &directory, entry);
        }
        cursor.after.insert(
            module,
            entries[(last.start + last.count - 1) % entries.len()].file_name(),
        );
    }

    fn collect_entry(
        &mut self,
        root: &LogRoot,
        module: &'static str,
        directory: &cap_std::fs::Dir,
        entry: &DirEntry,
    ) {
        let Some((name, modified, length)) = self.validated_entry(entry) else {
            return;
        };
        if modified > self.now {
            self.report.skipped_future += 1;
            return;
        }
        if self
            .now
            .duration_since(modified)
            .is_ok_and(|age| age < self.policy.recent_mtime_guard)
        {
            self.report.skipped_recent += 1;
            return;
        }
        let path = root.file_path(module, &name);
        if self.active.contains(&path) {
            self.report.skipped_active += 1;
            return;
        }
        let expired = self.policy.max_age.is_some_and(|max_age| {
            self.now
                .duration_since(modified)
                .is_ok_and(|age| age > max_age)
        });
        if !expired {
            return;
        }
        match self
            .active
            .delete_unless_active(&path, || directory.remove_file(&name))
        {
            Ok(true) => {
                self.report.deleted += 1;
                self.report.bytes_deleted = self.report.bytes_deleted.saturating_add(length);
            }
            Ok(false) => self.report.skipped_active += 1,
            Err(error) if is_locked(&error) => self.report.skipped_locked += 1,
            Err(_) => self.report.errors += 1,
        }
    }

    fn validated_entry(&mut self, entry: &DirEntry) -> Option<(String, SystemTime, u64)> {
        let Ok(file_type) = entry.file_type() else {
            self.report.errors += 1;
            return None;
        };
        if file_type.is_symlink() {
            self.report.skipped_symlink += 1;
            return None;
        }
        if file_type.is_dir() {
            self.report.skipped_nested += 1;
            return None;
        }
        if !file_type.is_file() {
            self.report.skipped_unknown += 1;
            return None;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            self.report.skipped_unknown += 1;
            return None;
        };
        let Some((_prefix, _date)) = parse_log_file_name(&name) else {
            self.report.skipped_unknown += 1;
            return None;
        };
        let Ok(metadata) = entry.metadata() else {
            self.report.errors += 1;
            return None;
        };
        let Ok(modified) = metadata.modified().map(|modified| modified.into_std()) else {
            self.report.errors += 1;
            return None;
        };
        Some((name, modified, metadata.len()))
    }
}

fn read_entries(read_dir: cap_std::fs::ReadDir) -> (Vec<DirEntry>, usize) {
    read_dir.fold(
        (Vec::new(), 0),
        |(mut entries, errors), entry| match entry {
            Ok(entry) => {
                entries.push(entry);
                (entries, errors)
            }
            Err(_) => (entries, errors + 1),
        },
    )
}

struct Window {
    start: usize,
    count: usize,
}

fn rotate_window(
    module: &'static str,
    entries: &[DirEntry],
    cursor: &SweepCursor,
    limit: usize,
) -> Option<Window> {
    if entries.is_empty() || limit == 0 {
        return None;
    }
    let start = cursor
        .after
        .get(module)
        .map(|after| entries.partition_point(|entry| entry.file_name() <= *after))
        .unwrap_or(0)
        % entries.len();
    Some(Window {
        start,
        count: entries.len().min(limit),
    })
}

fn is_locked(error: &io::Error) -> bool {
    if error.kind() == io::ErrorKind::PermissionDenied {
        return true;
    }
    #[cfg(unix)]
    if matches!(error.raw_os_error(), Some(13 | 16)) {
        return true;
    }
    #[cfg(windows)]
    if matches!(error.raw_os_error(), Some(5 | 32 | 33)) {
        return true;
    }
    false
}

/// Parses `main-YYYY-MM-DD.log` or `worker-<kind>-YYYY-MM-DD.log`.
///
/// The date must be a real calendar date; the prefix characters are limited
/// to the worker names the launcher itself can produce.
pub(crate) fn parse_log_file_name(name: &str) -> Option<(String, Date)> {
    let stem = name.strip_suffix(LOG_SUFFIX)?;
    if stem.len() <= DATE_LENGTH + SEPARATOR_LENGTH {
        return None;
    }
    let date_start = stem.len() - DATE_LENGTH;
    if stem.as_bytes().get(date_start - SEPARATOR_LENGTH) != Some(&b'-') {
        return None;
    }
    let prefix = &stem[..date_start - SEPARATOR_LENGTH];
    if !valid_prefix(prefix) {
        return None;
    }
    let date = parse_date(&stem[date_start..])?;
    Some((prefix.to_owned(), date))
}

fn valid_prefix(prefix: &str) -> bool {
    if prefix == MAIN_PREFIX {
        return true;
    }
    prefix
        .strip_prefix(WORKER_PREFIX)
        .is_some_and(valid_worker_kind)
}

fn parse_date(text: &str) -> Option<Date> {
    let mut parts = text.split('-');
    let (Some(year), Some(month), Some(day), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    if year.len() != 4
        || month.len() != 2
        || day.len() != 2
        || ![year, month, day]
            .iter()
            .all(|part| part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    Date::new(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?).ok()
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/observability/src/cleanup/scan.rs"]
mod tests;
