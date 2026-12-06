// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Selects compatible mods for an instance upgrade and resolves their blockers.

use axlauncher_domain::content::ProjectRef;
use std::collections::{HashMap, VecDeque};

use axlauncher_content_index::{
    ContentIndex, DependencyKind, IndexError, Sha1, Target, UpgradeVersions, VersionRecord,
};

use crate::{ContentEntry, targets};

use super::replacement_name;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceUpgradeModReason {
    Vanilla,
    Unidentified,
    CatalogUnavailable,
    NoCompatibleDownload,
    DependencyConflict,
}

#[derive(Debug, PartialEq, Eq)]
pub enum InstanceUpgradeModAction<'a> {
    Keep,
    Replace(&'a str),
    Disable(InstanceUpgradeModReason),
}

#[derive(Clone)]
pub struct InstanceUpgradeMod {
    path: String,
    sha1: Option<Sha1>,
    project: Option<ProjectRef>,
    change: Change,
    force_keep: bool,
    blocked: bool,
}

#[derive(Clone)]
enum Change {
    Keep(Option<Box<VersionRecord>>),
    KeepUnverified,
    Replace {
        candidate: Box<VersionRecord>,
        installed_name: Option<String>,
    },
    Disable(InstanceUpgradeModReason),
}

impl InstanceUpgradeMod {
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn action(&self) -> InstanceUpgradeModAction<'_> {
        if self.blocked {
            return InstanceUpgradeModAction::Disable(InstanceUpgradeModReason::DependencyConflict);
        }
        match &self.change {
            Change::Keep(_) | Change::KeepUnverified => InstanceUpgradeModAction::Keep,
            Change::Replace { candidate, .. } => {
                InstanceUpgradeModAction::Replace(&candidate.label)
            }
            Change::Disable(_) if self.force_keep => InstanceUpgradeModAction::Keep,
            Change::Disable(reason) => InstanceUpgradeModAction::Disable(*reason),
        }
    }

    pub fn keeps_unverified(&self) -> bool {
        self.force_keep || matches!(self.change, Change::KeepUnverified)
    }

    pub fn is_overridden(&self) -> bool {
        self.force_keep
    }

    pub fn sha1(&self) -> Option<&Sha1> {
        self.sha1.as_ref()
    }

    fn planned_version(&self) -> Option<&VersionRecord> {
        if self.force_keep {
            return None;
        }
        match &self.change {
            Change::Keep(version) => version.as_deref(),
            Change::Replace { candidate, .. } => Some(candidate),
            Change::Disable(_) | Change::KeepUnverified => None,
        }
    }

    pub fn replacement(&self) -> Option<&VersionRecord> {
        match &self.change {
            Change::Replace { candidate, .. } if !self.blocked => Some(candidate),
            _ => None,
        }
    }

    pub fn replacement_file_name(&self, published_name: &str) -> Option<String> {
        let Change::Replace { installed_name, .. } = &self.change else {
            return None;
        };
        let (_, current) = self.path.rsplit_once('/')?;
        Some(replacement_name(
            current,
            installed_name.as_deref(),
            published_name,
        ))
    }
}

/// Plans mod changes from the existing catalog index and hashed inventory.
pub fn plan_upgrade_mods(
    index: &ContentIndex,
    entries: Vec<ContentEntry>,
    target: Option<&Target>,
    vanilla: bool,
    catalog_incomplete: bool,
    valid_mod_name: fn(&str) -> bool,
) -> Result<Vec<InstanceUpgradeMod>, IndexError> {
    let Some(target) = target else {
        return Ok(entries
            .into_iter()
            .map(|entry| {
                plan_mod(
                    entry,
                    UpgradeVersions::default(),
                    None,
                    vanilla,
                    false,
                    valid_mod_name,
                )
            })
            .collect());
    };
    let hashes: Vec<_> = entries
        .iter()
        .filter_map(|entry| entry.enabled_sha1().cloned())
        .collect();
    let versions = index.session()?.upgrade_versions(&hashes, target)?;
    let mut versions = versions.into_iter();
    let mut actions: Vec<_> = entries
        .into_iter()
        .map(|entry| {
            let metadata = if entry.enabled_sha1().is_some() {
                versions.next().unwrap_or_default()
            } else {
                UpgradeVersions::default()
            };
            plan_mod(
                entry,
                metadata,
                Some(target),
                vanilla,
                catalog_incomplete,
                valid_mod_name,
            )
        })
        .collect();
    check_dependencies(&mut actions);
    Ok(actions)
}

fn plan_mod(
    entry: ContentEntry,
    versions: UpgradeVersions,
    target: Option<&Target>,
    vanilla: bool,
    catalog_incomplete: bool,
    valid_mod_name: fn(&str) -> bool,
) -> InstanceUpgradeMod {
    use InstanceUpgradeModReason::{
        CatalogUnavailable, NoCompatibleDownload, Unidentified, Vanilla,
    };
    let project = versions
        .installed
        .as_ref()
        .map(|version| version.project.clone());
    let change = match (entry.enabled, vanilla, target, versions.installed) {
        (false, ..) => Change::Keep(None),
        (true, true, ..) => Change::Disable(Vanilla),
        (true, _, None, _) => Change::Disable(NoCompatibleDownload),
        (true, _, _, None) if catalog_incomplete => Change::KeepUnverified,
        (true, _, _, None) => Change::Disable(Unidentified),
        (true, _, Some(target), Some(installed)) => {
            if targets::matches_target(&installed, target, false) {
                Change::Keep(Some(Box::new(installed)))
            } else if let Some(candidate) = versions
                .candidate
                .filter(|candidate| candidate.file_name.as_deref().is_some_and(valid_mod_name))
            {
                Change::Replace {
                    candidate: Box::new(candidate),
                    installed_name: installed.file_name,
                }
            } else if versions.checked {
                Change::Disable(NoCompatibleDownload)
            } else if catalog_incomplete {
                Change::KeepUnverified
            } else {
                Change::Disable(CatalogUnavailable)
            }
        }
    };
    InstanceUpgradeMod {
        path: entry.relative_path,
        sha1: entry.sha1,
        project,
        change,
        force_keep: false,
        blocked: false,
    }
}

/// Changes a blocker decision and recalculates the existing plan without I/O.
pub fn override_upgrade_blocker(
    actions: &mut [InstanceUpgradeMod],
    path: &str,
    keep: bool,
) -> bool {
    let Some(item) = actions.iter_mut().find(|item| item.path() == path) else {
        return false;
    };
    if !matches!(item.action(), InstanceUpgradeModAction::Disable(_)) && !item.is_overridden() {
        return false;
    }
    item.force_keep = keep;
    check_dependencies(actions);
    true
}

fn check_dependencies(actions: &mut [InstanceUpgradeMod]) {
    let mut enabled = HashMap::<ProjectRef, usize>::new();
    for action in actions.iter_mut() {
        action.blocked = false;
        if (action.planned_version().is_some() || action.keeps_unverified())
            && let Some(project) = &action.project
        {
            *enabled.entry(project.clone()).or_default() += 1;
        }
    }

    let mut pending = VecDeque::new();
    let mut dependents = HashMap::<ProjectRef, Vec<usize>>::new();
    for (index, action) in actions.iter().enumerate() {
        if let Some(version) = action.planned_version() {
            collect_requirements(index, version, &enabled, &mut dependents, &mut pending);
        }
    }
    disable_pending(actions, &mut enabled, &mut dependents, &mut pending);

    // Mods with missing requirements cannot conflict with the remaining mods.
    for index in 0..actions.len() {
        let action = &actions[index];
        if !action.blocked
            && action
                .planned_version()
                .is_some_and(|version| conflicts_with_enabled(version, &enabled))
        {
            pending.push_back(index);
            disable_pending(actions, &mut enabled, &mut dependents, &mut pending);
        }
    }
}

fn disable_pending(
    actions: &mut [InstanceUpgradeMod],
    enabled: &mut HashMap<ProjectRef, usize>,
    dependents: &mut HashMap<ProjectRef, Vec<usize>>,
    pending: &mut VecDeque<usize>,
) {
    while let Some(index) = pending.pop_front() {
        let action = &mut actions[index];
        if action.blocked {
            continue;
        }
        action.blocked = true;
        let Some(project) = &action.project else {
            continue;
        };
        let Some(count) = enabled.get_mut(project) else {
            continue;
        };
        *count -= 1;
        if *count == 0
            && let Some(waiting) = dependents.remove(project)
        {
            pending.extend(waiting);
        }
    }
}

fn collect_requirements(
    index: usize,
    version: &VersionRecord,
    enabled: &HashMap<ProjectRef, usize>,
    dependents: &mut HashMap<ProjectRef, Vec<usize>>,
    pending: &mut VecDeque<usize>,
) {
    for dependency in version
        .dependencies
        .iter()
        .filter(|dependency| dependency.kind == DependencyKind::Required)
    {
        match dependency
            .project
            .as_ref()
            .filter(|project| enabled.contains_key(*project))
        {
            Some(project) => dependents.entry(project.clone()).or_default().push(index),
            None => pending.push_back(index),
        }
    }
}

fn conflicts_with_enabled(version: &VersionRecord, enabled: &HashMap<ProjectRef, usize>) -> bool {
    version.dependencies.iter().any(|dependency| {
        dependency.kind == DependencyKind::Incompatible
            && dependency
                .project
                .as_ref()
                .and_then(|project| enabled.get(project))
                .is_some_and(|count| *count > 0)
    })
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/owners/content/instance_content/src/operations/instance_upgrade.rs"]
mod tests;
