// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use axlauncher_content_index::{ContentIndex, hash_file};
use axlauncher_domain::{
    content::{Platform, ProjectRef},
    pack::{PackLock, PackPath},
};
use axlauncher_instance_content::operations::{InstanceUpgradeMod, InstanceUpgradeModAction};
use axlauncher_modpack::upgrade::{DiskFile, FileAction, UpgradePlan};
use axlauncher_state::profile::{self, ResourceKind};
use axlauncher_storage::{DataDir, InstanceFileBlocker, InstanceFiles};

use super::{ModpackInstallError, message};

type Projects = BTreeMap<PackPath, ProjectRef>;

pub(super) struct Snapshot {
    files: BTreeMap<PackPath, DiskFile>,
    blockers: Blockers,
    mods: Option<BTreeSet<PackPath>>,
}

impl Snapshot {
    pub(super) fn capture(
        dir: &Path,
        data: &DataDir,
        old: &PackLock,
        next: &PackLock,
        check_mods: bool,
        cancel: &axlauncher_worker::Cancellation,
        cancelled: impl Fn() -> bool,
    ) -> Result<(Self, Projects), ModpackInstallError> {
        let resources = profile::scan_resources(dir)?;
        let indexed: BTreeSet<_> = resources
            .iter()
            .filter(|item| item.enabled.is_some())
            .filter_map(|item| super::super::lock::enabled_path(&item.relative_path).ok())
            .collect();
        let paths: BTreeSet<_> = old
            .files
            .keys()
            .chain(next.files.keys())
            .chain(&indexed)
            .collect();
        let (files, blockers) = read_paths(dir, paths, &cancelled)?;
        let projects = identify(data, old, next, &indexed, &files, cancel)?;
        let mods = check_mods.then(|| mod_paths(dir)).transpose()?;
        Ok((
            Self {
                files,
                blockers,
                mods,
            },
            projects,
        ))
    }

    pub(super) fn compare(
        &self,
        old: &PackLock,
        new: &PackLock,
        projects: &Projects,
    ) -> Result<UpgradePlan, ModpackInstallError> {
        let plan = axlauncher_modpack::upgrade::plan_upgrade(old, new, &self.files, projects);
        self.validate_layout(&plan)?;
        Ok(plan)
    }

    pub(super) fn present_mode(&self, path: &PackPath) -> Option<bool> {
        self.files.get(path).map(|file| file.disabled)
    }

    pub(super) fn incompatible(
        &self,
        plan: &UpgradePlan,
        mods: &[InstanceUpgradeMod],
    ) -> Result<Vec<String>, ModpackInstallError> {
        let paths = mods
            .iter()
            .map(|item| super::super::lock::enabled_path(item.path()).map_err(message))
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(expected) = &self.mods
            && !expected.iter().eq(paths.iter().collect::<BTreeSet<_>>())
        {
            return Err(ModpackInstallError::UpgradeDrift);
        }
        let displaced: BTreeSet<_> = plan
            .rows
            .iter()
            .filter(|row| {
                !matches!(
                    row.action,
                    FileAction::Keep { .. } | FileAction::Conflict(_)
                )
            })
            .filter_map(|row| row.previous.as_ref())
            .collect();
        paths
            .into_iter()
            .zip(mods)
            .filter(|(path, _)| !displaced.contains(path))
            .filter_map(|(path, item)| incompatible_mod(&self.files, path, item).transpose())
            .collect()
    }

    fn validate_layout(&self, plan: &UpgradePlan) -> Result<(), ModpackInstallError> {
        let deleted: BTreeSet<_> = plan
            .rows
            .iter()
            .filter(|row| row.action == FileAction::Delete)
            .filter_map(|row| row.previous.as_ref())
            .filter_map(|path| Some((path, self.files.get(path)?.disabled)))
            .map(|(path, disabled)| {
                actual_path(path, disabled).map(|path| path.as_str().to_owned())
            })
            .collect::<Result<_, _>>()?;
        let installed = plan
            .rows
            .iter()
            .filter(|row| {
                !matches!(
                    row.action,
                    FileAction::Keep { .. } | FileAction::KeepMissing
                )
            })
            .filter_map(|row| row.next.as_ref());
        let obstruction = installed
            .filter_map(|path| self.blockers.get(path))
            .flatten()
            .find(|(path, blocker)| path.is_preserved() || !clears(blocker, &deleted));
        if let Some((path, _)) = obstruction {
            return Err(message(format!(
                "Cannot install {} because it overlaps modified or unmanaged instance files.",
                path.as_str()
            )));
        }
        Ok(())
    }

    pub(super) fn clear_directory(
        &self,
        files: &InstanceFiles<'_>,
        path: &PackPath,
        actual: &PackPath,
    ) -> std::io::Result<()> {
        let directory =
            self.blockers
                .get(path)
                .into_iter()
                .flatten()
                .any(|(candidate, blocker)| {
                    candidate == actual && matches!(blocker, InstanceFileBlocker::Directory(_))
                });
        if directory {
            files.remove_empty_tree(actual.as_str())?;
        }
        Ok(())
    }

    pub(super) fn verify(
        &self,
        dir: &Path,
        plan: &UpgradePlan,
        cancelled: impl Fn() -> bool,
    ) -> Result<(), ModpackInstallError> {
        let touched = plan
            .rows
            .iter()
            .filter(|row| !matches!(row.action, FileAction::Keep { .. }))
            .flat_map(|row| row.previous.iter().chain(row.next.iter()));
        if let Some(mods) = &self.mods
            && &mod_paths(dir)? != mods
        {
            return Err(ModpackInstallError::UpgradeDrift);
        }
        let paths: BTreeSet<_> = touched.chain(self.mods.iter().flatten()).collect();
        paths.into_iter().try_for_each(|path| {
            verify_path(
                dir,
                path,
                self.files.get(path),
                self.blockers.get(path),
                &cancelled,
            )
        })
    }
}

fn clears(blocker: &InstanceFileBlocker, deleted: &BTreeSet<String>) -> bool {
    match blocker {
        InstanceFileBlocker::Ancestor(file) => deleted.contains(file),
        InstanceFileBlocker::Directory(files) => files.iter().all(|file| deleted.contains(file)),
    }
}

fn read_paths(
    dir: &Path,
    paths: BTreeSet<&PackPath>,
    cancelled: &impl Fn() -> bool,
) -> Result<(BTreeMap<PackPath, DiskFile>, Blockers), ModpackInstallError> {
    let mut files = BTreeMap::new();
    let mut blockers = BTreeMap::new();
    for path in paths {
        let (file, blocked) = read(dir, path, cancelled)?;
        if let Some(file) = file {
            files.insert(path.clone(), file);
        }
        if !blocked.is_empty() {
            blockers.insert(path.clone(), blocked);
        }
    }
    Ok((files, blockers))
}

type PathBlockers = Vec<(PackPath, InstanceFileBlocker)>;
type Blockers = BTreeMap<PackPath, PathBlockers>;

fn verify_path(
    dir: &Path,
    path: &PackPath,
    expected: Option<&DiskFile>,
    blockers: Option<&PathBlockers>,
    cancelled: &impl Fn() -> bool,
) -> Result<(), ModpackInstallError> {
    let (current, blocked) = read(dir, path, cancelled).map_err(|error| {
        tracing::debug!(path = path.as_str(), %error, "could not verify a reviewed pack path");
        ModpackInstallError::UpgradeDrift
    })?;
    (current.as_ref() == expected
        && blocked.as_slice() == blockers.map(Vec::as_slice).unwrap_or_default())
    .then_some(())
    .ok_or(ModpackInstallError::UpgradeDrift)
}

fn incompatible_mod(
    files: &BTreeMap<PackPath, DiskFile>,
    path: PackPath,
    item: &InstanceUpgradeMod,
) -> Result<Option<String>, ModpackInstallError> {
    let file = files.get(&path).ok_or(ModpackInstallError::UpgradeDrift)?;
    if item.sha1().is_some_and(|hash| hash.as_str() != file.sha1) {
        return Err(ModpackInstallError::UpgradeDrift);
    }
    Ok(
        (!file.disabled && !matches!(item.action(), InstanceUpgradeModAction::Keep))
            .then(|| path.as_str().to_owned()),
    )
}

fn mod_paths(dir: &Path) -> Result<BTreeSet<PackPath>, ModpackInstallError> {
    profile::scan_kind(dir, ResourceKind::Mod)?
        .iter()
        .map(|file| super::super::lock::enabled_path(&file.relative_path).map_err(message))
        .collect()
}

fn identify(
    data: &DataDir,
    old: &PackLock,
    next: &PackLock,
    indexed: &BTreeSet<PackPath>,
    files: &BTreeMap<PackPath, DiskFile>,
    cancel: &axlauncher_worker::Cancellation,
) -> Result<Projects, ModpackInstallError> {
    let entries = indexed
        .iter()
        .filter(|path| !old.files.contains_key(*path))
        .filter_map(|path| Some((path, files.get(path)?.sha1.parse().ok()?)));
    let (paths, hashes): (Vec<_>, Vec<_>) = entries.unzip();
    if paths.is_empty() {
        return Ok(BTreeMap::new());
    }
    let index = ContentIndex::new(data);
    let found = index
        .session()
        .and_then(|session| session.installed_matches(&hashes))
        .map_err(message)?;
    let query_modrinth = next.files.values().any(|file| {
        file.origin
            .as_ref()
            .is_some_and(|(project, _)| project.platform() == Some(Platform::Modrinth))
    });
    let remote = if query_modrinth {
        let unresolved = hashes
            .iter()
            .zip(&found)
            .filter(|(_, found)| found.is_none())
            .map(|(hash, _)| hash.as_str().to_owned())
            .collect();
        super::super::identify::files::resolve_on_worker(data.clone(), unresolved, cancel)?
    } else {
        super::super::identify::files::Origins::new()
    };
    Ok(paths
        .into_iter()
        .zip(hashes.into_iter().zip(found))
        .filter_map(|(path, (hash, item))| {
            let project = item.map(|item| item.project).or_else(|| {
                remote
                    .get(hash.as_str())
                    .map(|(project, _)| project.clone())
            })?;
            Some((path.clone(), project))
        })
        .collect())
}

pub(super) fn actual_path(
    path: &PackPath,
    disabled: bool,
) -> Result<PackPath, ModpackInstallError> {
    if disabled {
        PackPath::parse(&format!("{}.disabled", path.as_str())).map_err(message)
    } else {
        Ok(path.clone())
    }
}

fn read(
    dir: &Path,
    path: &PackPath,
    cancelled: &impl Fn() -> bool,
) -> Result<(Option<DiskFile>, PathBlockers), ModpackInstallError> {
    let files = InstanceFiles::new(dir);
    let mut blockers = Vec::new();
    let enabled = read_file(&files, path, &mut blockers)?;
    let disabled = match actual_path(path, true) {
        Ok(path) => read_file(&files, &path, &mut blockers)?,
        Err(_) => None,
    };
    let (file, disabled) = match (enabled, disabled) {
        (Some(_), Some(_)) => {
            return Err(message(format!(
                "Both enabled and disabled copies of {} exist.",
                path.as_str()
            )));
        }
        (Some(file), None) => (file, false),
        (None, Some(file)) => (file, true),
        (None, None) => return Ok((None, blockers)),
    };
    let sha1 = if path.is_preserved() {
        String::new()
    } else {
        hash_file(&file, cancelled)
            .map_err(message)?
            .sha1
            .to_string()
    };
    Ok((Some(DiskFile { sha1, disabled }), blockers))
}

fn read_file(
    files: &InstanceFiles<'_>,
    path: &PackPath,
    blockers: &mut PathBlockers,
) -> std::io::Result<Option<std::path::PathBuf>> {
    if let Some(blocker) = files.blocker(path.as_str())? {
        blockers.push((path.clone(), blocker));
        return Ok(None);
    }
    files.read(path.as_str())
}
