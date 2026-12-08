// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Compares a linked pack's previous files, the target release and the local copy.

use std::collections::{BTreeMap, BTreeSet};

use axlauncher_domain::{
    content::ProjectRef,
    pack::{LockedFile, PackLock, PackPath},
};

/// The observed file at an enabled path, with a local disable state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskFile {
    pub sha1: String,
    pub disabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conflict {
    ModifiedReplaced,
    ModifiedRemoved,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Resolution {
    #[default]
    KeepMine,
    UsePack,
}

/// The disk edit associated with one row of a pack-upgrade review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileAction {
    Keep { carry_disabled: bool },
    KeepMissing,
    Replace { carry_disabled: bool },
    Delete,
    Install,
    ReinstallMissing,
    BackupUserThenInstall,
    Conflict(Conflict),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpgradeRow {
    pub previous: Option<PackPath>,
    pub next: Option<PackPath>,
    pub action: FileAction,
}

/// Deterministically ordered decisions for the target release and remaining old files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpgradePlan {
    pub rows: Vec<UpgradeRow>,
}

impl UpgradePlan {
    pub fn required_files(
        &self,
        resolutions: &BTreeMap<PackPath, Resolution>,
    ) -> BTreeSet<&PackPath> {
        self.rows
            .iter()
            .filter_map(|row| row.file_to_acquire(resolutions))
            .collect()
    }
}

impl UpgradeRow {
    fn file_to_acquire(&self, resolutions: &BTreeMap<PackPath, Resolution>) -> Option<&PackPath> {
        let target = self.next.as_ref()?;
        match self.action {
            FileAction::Replace { .. }
            | FileAction::Install
            | FileAction::ReinstallMissing
            | FileAction::BackupUserThenInstall => Some(target),
            FileAction::Conflict(Conflict::ModifiedReplaced)
                if self
                    .previous
                    .as_ref()
                    .and_then(|path| resolutions.get(path))
                    == Some(&Resolution::UsePack) =>
            {
                Some(target)
            }
            _ => None,
        }
    }
}

/// Pairs releases by enabled path, then by unambiguous provider project identity.
pub fn plan_upgrade(
    old: &PackLock,
    new: &PackLock,
    disk: &BTreeMap<PackPath, DiskFile>,
    user_projects: &BTreeMap<PackPath, ProjectRef>,
) -> UpgradePlan {
    let pairs = previous_paths(old, new, disk);
    let user_projects = unique_projects(
        user_projects
            .iter()
            .filter(|(path, _)| !new.files.contains_key(*path)),
    );
    let new_projects = unique_projects(
        new.files
            .iter()
            .filter_map(|(path, file)| Some((path, &file.origin.as_ref()?.0))),
    );
    let mut plan = UpgradePlan::default();
    for (path, next) in &new.files {
        let previous = pairs
            .get(path)
            .and_then(|previous| old.files.get(previous).map(|file| (previous, file)));
        let user_copy = next.origin.as_ref().and_then(|(project, _)| {
            new_projects.get(project).copied().flatten()?;
            user_projects.get(project).copied().flatten()
        });
        let row = match previous {
            Some((previous, before)) => plan_existing(previous, before, path, next, disk),
            None => plan_new(path, next, disk, user_copy, old),
        };
        plan.rows.extend(row);
    }
    let paired: BTreeSet<_> = pairs.values().collect();
    plan.rows.extend(
        old.files
            .iter()
            .filter(|(path, _)| !paired.contains(path))
            .filter_map(|(path, old)| plan_removed(path, old, disk)),
    );
    plan
}

fn previous_paths(
    old: &PackLock,
    new: &PackLock,
    disk: &BTreeMap<PackPath, DiskFile>,
) -> BTreeMap<PackPath, PackPath> {
    let old_paths: BTreeMap<_, _> = old
        .files
        .keys()
        .map(|path| (path_key(path), path))
        .collect();
    let mut pairs: BTreeMap<_, _> = new
        .files
        .keys()
        .filter_map(|path| {
            let previous = old_paths.get(&path_key(path))?;
            Some((path.clone(), (*previous).clone()))
        })
        .collect();
    let used: BTreeSet<_> = pairs.values().collect();
    let old_projects = unique_projects(unpaired_projects(old, |path| !used.contains(path)));
    let new_projects = unique_projects(unpaired_projects(new, |path| !pairs.contains_key(path)));
    let moved = new_projects.into_iter().filter_map(|(project, path)| {
        let path = path.filter(|path| !disk.contains_key(*path))?;
        Some((
            path.clone(),
            old_projects.get(project).copied().flatten()?.clone(),
        ))
    });
    let moved: Vec<_> = moved.collect();
    pairs.extend(moved);
    pairs
}

fn path_key(path: &PackPath) -> String {
    crate::paths::path_key(path.as_str())
}

fn unpaired_projects<'a>(
    pack: &'a PackLock,
    unpaired: impl Fn(&PackPath) -> bool + 'a,
) -> impl Iterator<Item = (&'a PackPath, &'a ProjectRef)> {
    pack.files
        .iter()
        .filter(move |(path, _)| unpaired(path))
        .filter_map(|(path, file)| Some((path, &file.origin.as_ref()?.0)))
}

fn unique_projects<'a>(
    projects: impl Iterator<Item = (&'a PackPath, &'a ProjectRef)>,
) -> BTreeMap<&'a ProjectRef, Option<&'a PackPath>> {
    let mut unique = BTreeMap::new();
    for (path, project) in projects {
        unique
            .entry(project)
            .and_modify(|path| *path = None)
            .or_insert(Some(path));
    }
    unique
}

fn plan_existing(
    previous: &PackPath,
    old: &LockedFile,
    path: &PackPath,
    next: &LockedFile,
    disk: &BTreeMap<PackPath, DiskFile>,
) -> Option<UpgradeRow> {
    let current = disk.get(previous);
    let action = match current {
        None if next.option.is_some() && !next.preserved => FileAction::KeepMissing,
        None => FileAction::ReinstallMissing,
        Some(file) if old.preserved || next.preserved => {
            return Some(row(
                Some(previous),
                Some(previous),
                FileAction::Keep {
                    carry_disabled: file.disabled,
                },
            ));
        }
        Some(file) if previous == path && same_hash(&old.sha1, &next.sha1) => FileAction::Keep {
            carry_disabled: file.disabled,
        },
        Some(file) if same_hash(&file.sha1, &old.sha1) => FileAction::Replace {
            carry_disabled: file.disabled,
        },
        Some(_) => FileAction::Conflict(Conflict::ModifiedReplaced),
    };
    Some(row(Some(previous), Some(path), action))
}

fn plan_new(
    path: &PackPath,
    next: &LockedFile,
    disk: &BTreeMap<PackPath, DiskFile>,
    project_copy: Option<&PackPath>,
    old: &PackLock,
) -> Option<UpgradeRow> {
    if next.preserved && disk.contains_key(path) {
        return None;
    }
    let existing = disk.contains_key(path).then_some(path).or_else(|| {
        project_copy.filter(|previous| {
            disk.contains_key(*previous)
                && !old.files.contains_key(*previous)
                && !previous.is_preserved()
        })
    });
    let action = if existing.is_some() {
        FileAction::BackupUserThenInstall
    } else {
        FileAction::Install
    };
    Some(row(existing, Some(path), action))
}

fn plan_removed(
    path: &PackPath,
    old: &LockedFile,
    disk: &BTreeMap<PackPath, DiskFile>,
) -> Option<UpgradeRow> {
    let current = disk.get(path)?;
    if old.preserved {
        return None;
    }
    let action = if same_hash(&current.sha1, &old.sha1) {
        FileAction::Delete
    } else {
        FileAction::Conflict(Conflict::ModifiedRemoved)
    };
    Some(row(Some(path), None, action))
}

fn row(previous: Option<&PackPath>, next: Option<&PackPath>, action: FileAction) -> UpgradeRow {
    UpgradeRow {
        previous: previous.cloned(),
        next: next.cloned(),
        action,
    }
}

fn same_hash(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/modpack/src/upgrade.rs"]
mod tests;
