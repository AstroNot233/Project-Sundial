// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use axlauncher_content_index::{ContentIndex, hash_file};
use axlauncher_domain::{
    content::ProjectRef,
    pack::{PackLock, PackPath},
};
use axlauncher_instance_content::operations::{InstanceUpgradeMod, InstanceUpgradeModAction};
use axlauncher_modpack::upgrade::{DiskFile, FileAction, UpgradePlan};
use axlauncher_state::profile::{self, ResourceKind};
use axlauncher_storage::{DataDir, InstanceFiles};

use super::{ModpackInstallError, message};

type Projects = BTreeMap<PackPath, ProjectRef>;

pub(super) struct Snapshot {
    files: BTreeMap<PackPath, DiskFile>,
    mods: Option<BTreeSet<PackPath>>,
}

impl Snapshot {
    pub(super) fn capture(
        dir: &Path,
        data: &DataDir,
        old: &PackLock,
        next: &PackLock,
        check_mods: bool,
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
        let files = read_paths(dir, paths, &cancelled)?;
        let projects = identify(data, old, &indexed, &files)?;
        let mods = check_mods.then(|| mod_paths(dir)).transpose()?;
        Ok((Self { files, mods }, projects))
    }

    pub(super) fn files(&self) -> &BTreeMap<PackPath, DiskFile> {
        &self.files
    }

    pub(super) fn incompatible(
        &self,
        old: &PackLock,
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
            .filter(|row| row.action == FileAction::BackupUserThenInstall)
            .filter_map(|row| row.previous.as_ref())
            .collect();
        paths
            .into_iter()
            .zip(mods)
            .filter(|(path, _)| !old.files.contains_key(path) && !displaced.contains(path))
            .filter_map(|(path, item)| incompatible_mod(&self.files, path, item).transpose())
            .collect()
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
        paths
            .into_iter()
            .try_for_each(|path| verify_path(dir, path, self.files.get(path), &cancelled))
    }
}

fn read_paths(
    dir: &Path,
    paths: BTreeSet<&PackPath>,
    cancelled: &impl Fn() -> bool,
) -> Result<BTreeMap<PackPath, DiskFile>, ModpackInstallError> {
    paths
        .into_iter()
        .filter_map(|path| {
            read(dir, path, cancelled)
                .map(|file| file.map(|file| (path.clone(), file)))
                .transpose()
        })
        .collect()
}

fn verify_path(
    dir: &Path,
    path: &PackPath,
    expected: Option<&DiskFile>,
    cancelled: &impl Fn() -> bool,
) -> Result<(), ModpackInstallError> {
    let current = read(dir, path, cancelled).map_err(|error| {
        tracing::debug!(path = path.as_str(), %error, "could not verify a reviewed pack path");
        ModpackInstallError::UpgradeDrift
    })?;
    (current.as_ref() == expected)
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
    indexed: &BTreeSet<PackPath>,
    files: &BTreeMap<PackPath, DiskFile>,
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
    Ok(paths
        .into_iter()
        .zip(found)
        .filter_map(|(path, item)| Some((path.clone(), item?.project)))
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
) -> Result<Option<DiskFile>, ModpackInstallError> {
    let files = InstanceFiles::new(dir);
    let enabled = files.read(path.as_str())?;
    let disabled = match actual_path(path, true) {
        Ok(path) => files.read(path.as_str())?,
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
        (None, None) => return Ok(None),
    };
    let sha1 = if path.is_preserved() {
        String::new()
    } else {
        hash_file(&file, cancelled)
            .map_err(message)?
            .sha1
            .to_string()
    };
    Ok(Some(DiskFile { sha1, disabled }))
}
