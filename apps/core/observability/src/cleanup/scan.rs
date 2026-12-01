// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use jiff::civil::Date;

use super::{ActiveFiles, RetentionPolicy};
use crate::log_modules::KNOWN_LOG_MODULES;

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

struct Candidate {
    module: &'static str,
    prefix: String,
    path: PathBuf,
    modified: SystemTime,
    length: u64,
}

struct SweepState<'a> {
    policy: &'a RetentionPolicy,
    now: SystemTime,
    active: &'a ActiveFiles,
    report: SweepReport,
    candidates: Vec<Candidate>,
}

/// Sweeps every allowlisted one-level module directory under `root`.
pub fn sweep_root(
    root: &Path,
    policy: &RetentionPolicy,
    now: SystemTime,
    active: &ActiveFiles,
) -> SweepReport {
    let mut state = SweepState::new(policy, now, active);
    if !state.root_usable(root) {
        return state.into_report();
    }
    for module in KNOWN_LOG_MODULES {
        state.collect(root, module);
    }
    state.finish()
}

/// Sweeps one allowlisted module directory under `root`.
pub fn sweep_module(
    root: &Path,
    module: &str,
    policy: &RetentionPolicy,
    now: SystemTime,
    active: &ActiveFiles,
) -> SweepReport {
    let Some(module) = KNOWN_LOG_MODULES
        .iter()
        .find(|known| **known == module)
        .copied()
    else {
        return SweepReport::default();
    };
    let mut state = SweepState::new(policy, now, active);
    if !state.root_usable(root) {
        return state.into_report();
    }
    state.collect(root, module);
    state.finish()
}

impl<'a> SweepState<'a> {
    fn new(policy: &'a RetentionPolicy, now: SystemTime, active: &'a ActiveFiles) -> Self {
        Self {
            policy,
            now,
            active,
            report: SweepReport::default(),
            candidates: Vec::new(),
        }
    }

    fn finish(mut self) -> SweepReport {
        let candidates = std::mem::take(&mut self.candidates);
        apply_policy(
            candidates,
            self.policy,
            self.now,
            self.active,
            &mut self.report,
        );
        self.report
    }

    fn root_usable(&mut self, root: &Path) -> bool {
        root_is_usable(root, &mut self.report)
    }

    fn into_report(self) -> SweepReport {
        self.report
    }

    fn collect(&mut self, root: &Path, module: &'static str) {
        let directory = root.join(module);
        let metadata = match fs::symlink_metadata(&directory) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return,
            Err(_) => {
                self.report.errors += 1;
                return;
            }
        };
        if is_redirect(&metadata) {
            self.report.skipped_symlink += 1;
            return;
        }
        if !metadata.is_dir() {
            self.report.skipped_unknown += 1;
            return;
        }
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(_) => {
                self.report.errors += 1;
                return;
            }
        };
        for entry in entries.take(self.policy.max_entries_per_dir) {
            self.report.scanned += 1;
            self.collect_entry(module, entry);
        }
    }

    fn collect_entry(&mut self, module: &'static str, entry: io::Result<fs::DirEntry>) {
        let Ok(entry) = entry else {
            self.report.errors += 1;
            return;
        };
        let path = entry.path();
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            self.report.errors += 1;
            return;
        };
        if is_redirect(&metadata) {
            self.report.skipped_symlink += 1;
            return;
        }
        if metadata.is_dir() {
            self.report.skipped_nested += 1;
            return;
        }
        if !metadata.is_file() {
            self.report.skipped_unknown += 1;
            return;
        }
        let Some(name) = path.file_name().and_then(std::ffi::OsStr::to_str) else {
            self.report.skipped_unknown += 1;
            return;
        };
        let Some((prefix, _date)) = parse_log_file_name(name) else {
            self.report.skipped_unknown += 1;
            return;
        };
        let Ok(modified) = metadata.modified() else {
            self.report.errors += 1;
            return;
        };
        if modified > self.now {
            self.report.skipped_future += 1;
            return;
        }
        let is_recent = self
            .now
            .duration_since(modified)
            .is_ok_and(|age| age < self.policy.recent_mtime_guard);
        if is_recent {
            self.report.skipped_recent += 1;
            return;
        }
        if self.active.contains(&path) {
            self.report.skipped_active += 1;
            return;
        }
        self.candidates.push(Candidate {
            module,
            prefix,
            path,
            modified,
            length: metadata.len(),
        });
    }
}

fn root_is_usable(root: &Path, report: &mut SweepReport) -> bool {
    let metadata = match fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return false,
        Err(_) => {
            report.root_rejected = true;
            return false;
        }
    };
    if is_redirect(&metadata) || !metadata.is_dir() {
        report.root_rejected = true;
        return false;
    }
    true
}

fn apply_policy(
    candidates: Vec<Candidate>,
    policy: &RetentionPolicy,
    now: SystemTime,
    active: &ActiveFiles,
    report: &mut SweepReport,
) {
    let kept = apply_age(candidates, policy.max_age, now, active, report);
    let kept = apply_file_limit(kept, policy.max_files, active, report);
    apply_byte_limit(kept, policy.max_bytes, active, report);
}

fn apply_age(
    candidates: Vec<Candidate>,
    max_age: Option<Duration>,
    now: SystemTime,
    active: &ActiveFiles,
    report: &mut SweepReport,
) -> Vec<Candidate> {
    let mut kept = Vec::new();
    for candidate in candidates {
        let expired = max_age.is_some_and(|max_age| {
            now.duration_since(candidate.modified)
                .is_ok_and(|age| age > max_age)
        });
        if expired {
            delete(&candidate, active, report);
        } else {
            kept.push(candidate);
        }
    }
    kept
}

fn apply_file_limit(
    candidates: Vec<Candidate>,
    max_files: Option<usize>,
    active: &ActiveFiles,
    report: &mut SweepReport,
) -> Vec<Candidate> {
    let Some(max_files) = max_files else {
        return candidates;
    };
    let mut groups: BTreeMap<(&'static str, String), Vec<Candidate>> = BTreeMap::new();
    for candidate in candidates {
        groups
            .entry((candidate.module, candidate.prefix.clone()))
            .or_default()
            .push(candidate);
    }
    let mut kept = Vec::new();
    for mut group in groups.into_values() {
        group.sort_by_key(|candidate| std::cmp::Reverse(candidate.modified));
        let mut group = group.into_iter();
        kept.extend(group.by_ref().take(max_files));
        for candidate in group {
            delete(&candidate, active, report);
        }
    }
    kept
}

fn apply_byte_limit(
    mut candidates: Vec<Candidate>,
    max_bytes: Option<u64>,
    active: &ActiveFiles,
    report: &mut SweepReport,
) {
    let Some(max_bytes) = max_bytes else {
        return;
    };
    candidates.sort_by_key(|candidate| candidate.modified);
    let mut total: u64 = candidates.iter().map(|candidate| candidate.length).sum();
    while total > max_bytes && candidates.len() > 1 {
        let candidate = candidates.remove(0);
        if delete(&candidate, active, report) {
            total = total.saturating_sub(candidate.length);
        }
    }
}

fn delete(candidate: &Candidate, active: &ActiveFiles, report: &mut SweepReport) -> bool {
    match active.delete_unless_active(&candidate.path, || fs::remove_file(&candidate.path)) {
        Ok(true) => {
            report.deleted += 1;
            report.bytes_deleted = report.bytes_deleted.saturating_add(candidate.length);
            true
        }
        Ok(false) => {
            report.skipped_active += 1;
            false
        }
        Err(error) if is_locked(&error) => {
            report.skipped_locked += 1;
            false
        }
        Err(_) => {
            report.errors += 1;
            false
        }
    }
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

/// True for a symlink, junction or other Windows reparse point.
pub(crate) fn is_redirect(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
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
    let Some(kind) = prefix.strip_prefix(WORKER_PREFIX) else {
        return false;
    };
    !kind.is_empty()
        && kind.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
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
