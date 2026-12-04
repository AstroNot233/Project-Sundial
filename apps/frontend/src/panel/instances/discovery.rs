// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};

use axlauncher_core::desktop::instance_model::{
    Instance, InstanceDirectorySnapshot, InstanceDiscovery, InstanceId, InstanceRoot,
    discover_changed_root, discover_root,
};
use axlauncher_core::storage::{DataDir, DataPath};
use axlauncher_ui::Task;

pub(in crate::panel) struct InstancesState {
    roots: Vec<(InstanceRoot, InstanceDiscovery)>,
    selected: Option<PathBuf>,
    directory_check: Option<Task<()>>,
    directory_check_pending: bool,
}

impl InstancesState {
    pub(in crate::panel) fn begin_directory_check(
        &mut self,
        start: impl FnOnce(DirectoryCheck) -> Task<()>,
    ) {
        if self.directory_check.is_some() {
            self.directory_check_pending = true;
            return;
        }
        let roots = self
            .roots
            .iter()
            .map(|(root, discovery)| (root.clone(), discovery.directory_snapshot().clone()))
            .collect();
        self.directory_check = Some(start(DirectoryCheck(roots)));
    }

    pub(in crate::panel) fn finish_directory_check(
        &mut self,
        updates: Vec<DirectoryUpdate>,
    ) -> (bool, bool) {
        self.directory_check = None;
        let changed = self.apply_directory_updates(updates);
        (changed, std::mem::take(&mut self.directory_check_pending))
    }

    pub(in crate::panel) fn new(roots: Vec<(InstanceRoot, InstanceDiscovery)>) -> Self {
        let mut state = Self {
            roots,
            selected: None,
            directory_check: None,
            directory_check_pending: false,
        };
        state.restore(None);
        state
    }

    pub(in crate::panel) fn replace(
        &mut self,
        roots: Vec<(InstanceRoot, InstanceDiscovery)>,
        preserve_selection: bool,
    ) {
        self.directory_check = None;
        self.directory_check_pending = false;
        let previous = self
            .selected()
            .filter(|_| preserve_selection)
            .map(|entry| (entry.id(), entry.location().directory().to_path_buf()));
        self.roots = roots;
        self.restore(previous);
    }

    pub(in crate::panel) fn rebind(
        &mut self,
        roots: impl Iterator<Item = InstanceRoot>,
        same_data: bool,
        same_workspace: bool,
    ) {
        let previous = self
            .selected()
            .filter(|_| same_data)
            .map(|entry| (entry.id(), entry.location().directory().to_path_buf()));
        self.directory_check = None;
        self.directory_check_pending = false;
        let mut current = std::mem::take(&mut self.roots);
        self.roots = roots
            .map(|root| {
                let keep = same_data && (same_workspace || root != InstanceRoot::Workspace);
                let snapshot = take_snapshot(&mut current, &root, keep);
                (root, snapshot)
            })
            .collect();
        self.restore(previous);
    }

    pub(super) fn refresh_root(&mut self, data: &DataDir, root: &InstanceRoot) {
        let previous = self
            .selected()
            .map(|entry| (entry.id(), entry.location().directory().to_path_buf()));
        if let Some((_, snapshot)) = self
            .roots
            .iter_mut()
            .find(|(candidate, _)| candidate == root)
        {
            *snapshot = discover_root(data, root);
            self.restore(previous);
        }
    }

    pub(super) fn refresh_installed(
        &mut self,
        current: Option<&DataDir>,
        job: &DataDir,
        directory: &Path,
    ) -> bool {
        let workspace = job.path(DataPath::Workspace);
        if current.map(|paths| paths.path(DataPath::Workspace)) != Some(workspace) {
            return false;
        }
        self.roots
            .iter_mut()
            .any(|(_, snapshot)| snapshot.refresh_installed_profile(directory))
    }

    pub(super) fn entries(&self) -> impl Iterator<Item = &Instance> {
        self.roots
            .iter()
            .flat_map(|(_, snapshot)| &snapshot.instances)
    }

    pub(super) fn issues(&self) -> impl Iterator<Item = &String> {
        self.roots.iter().flat_map(|(_, snapshot)| &snapshot.issues)
    }

    pub(in crate::panel) fn selected(&self) -> Option<&Instance> {
        self.find(self.selected.as_deref()?)
    }

    pub(super) fn is_selected(&self, directory: &Path) -> bool {
        self.selected.as_deref() == Some(directory)
    }

    pub(super) fn select(&mut self, directory: &Path) -> bool {
        if self.selected.as_deref() == Some(directory) || self.find(directory).is_none() {
            return false;
        }
        self.selected = Some(directory.to_path_buf());
        true
    }

    pub(super) fn find(&self, directory: &Path) -> Option<&Instance> {
        self.entries()
            .find(|entry| entry.location().directory() == directory)
    }

    pub(super) fn find_by_id(&self, id: InstanceId) -> Option<&Instance> {
        self.entries().find(|entry| entry.id() == id)
    }

    fn restore(&mut self, previous: Option<(InstanceId, PathBuf)>) {
        let next = previous
            .as_ref()
            .and_then(|(id, directory)| self.match_previous(*id, directory));
        let selection = next
            .or_else(|| self.entries().next())
            .map(|entry| entry.location().directory().to_path_buf());
        self.selected = selection;
    }

    fn match_previous(&self, id: InstanceId, directory: &Path) -> Option<&Instance> {
        let mut same = self.entries().filter(|entry| entry.id() == id);
        let first = same.next()?;
        if first.location().directory() == directory || same.next().is_none() {
            return Some(first);
        }
        self.find(directory).filter(|entry| entry.id() == id)
    }
}

fn take_snapshot(
    current: &mut [(InstanceRoot, InstanceDiscovery)],
    root: &InstanceRoot,
    keep: bool,
) -> InstanceDiscovery {
    current
        .iter_mut()
        .find(|(existing, _)| keep && existing == root)
        .map_or_else(InstanceDiscovery::default, |(_, snapshot)| {
            std::mem::take(snapshot)
        })
}

pub(in crate::panel) struct DirectoryCheck(Vec<(InstanceRoot, InstanceDirectorySnapshot)>);

impl DirectoryCheck {
    pub(in crate::panel) fn run(self, paths: &DataDir) -> Vec<DirectoryUpdate> {
        self.0
            .into_iter()
            .filter_map(|(root, previous)| {
                let discovery = discover_changed_root(paths, &root, &previous)?;
                Some(DirectoryUpdate {
                    root,
                    previous,
                    discovery,
                })
            })
            .collect()
    }
}

pub(in crate::panel) struct DirectoryUpdate {
    root: InstanceRoot,
    previous: InstanceDirectorySnapshot,
    discovery: InstanceDiscovery,
}

impl InstancesState {
    fn apply_directory_updates(&mut self, updates: Vec<DirectoryUpdate>) -> bool {
        if updates.is_empty() {
            return false;
        }
        let previous = self
            .selected()
            .map(|entry| (entry.id(), entry.location().directory().to_path_buf()));
        let mut changed = false;
        for update in updates {
            changed |= self.apply_directory_update(update);
        }
        if changed {
            self.restore(previous);
        }
        changed
    }

    fn apply_directory_update(&mut self, update: DirectoryUpdate) -> bool {
        let Some((_, snapshot)) = self
            .roots
            .iter_mut()
            .find(|(root, _)| *root == update.root)
            .filter(|(_, snapshot)| snapshot.directory_snapshot().same_scan(&update.previous))
        else {
            return false;
        };
        *snapshot = update.discovery;
        true
    }
}
