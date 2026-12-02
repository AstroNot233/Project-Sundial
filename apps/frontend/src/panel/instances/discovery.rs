// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};

use axlauncher_core::desktop::instance_model::{
    Instance, InstanceDiscovery, InstanceId, InstanceRoot, discover_root,
};
use axlauncher_core::storage::{DataDir, DataPath};

pub(in crate::panel) struct InstancesState {
    roots: Vec<(InstanceRoot, InstanceDiscovery)>,
    selected: Option<PathBuf>,
}

impl InstancesState {
    pub(in crate::panel) fn new(roots: Vec<(InstanceRoot, InstanceDiscovery)>) -> Self {
        let mut state = Self {
            roots,
            selected: None,
        };
        state.restore(None);
        state
    }

    pub(in crate::panel) fn replace(
        &mut self,
        roots: Vec<(InstanceRoot, InstanceDiscovery)>,
        preserve_selection: bool,
    ) {
        let previous = self
            .selected()
            .filter(|_| preserve_selection)
            .map(|entry| (entry.id(), entry.location().directory().to_path_buf()));
        self.roots = roots;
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
        let Some(entry) = self
            .roots
            .iter_mut()
            .flat_map(|(_, snapshot)| &mut snapshot.instances)
            .find(|entry| entry.location().directory() == directory)
        else {
            return false;
        };
        entry.refresh_profile();
        true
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
