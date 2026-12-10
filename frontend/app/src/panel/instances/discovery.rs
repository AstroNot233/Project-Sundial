// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axlauncher_core::desktop::bootstrap::DataRoot;
use axlauncher_core::desktop::events::DesktopEvents;
use axlauncher_core::desktop::instance_model::{
    Instance, InstanceDirectorySnapshot, InstanceDiscovery, InstanceId, InstanceRoot,
};
use axlauncher_core::desktop::instance_queries::{
    DirectoryCheck, DirectoryUpdate, InstanceReadError, check_directories,
};
use axlauncher_core::desktop::instances::RootUpdate;
use axlauncher_ui::{Context, Task};

use super::RootView;

pub(in crate::panel) struct InstancesState {
    roots: Vec<(InstanceRoot, InstanceDiscovery)>,
    selected: Option<PathBuf>,
    directory_check: Option<Task<()>>,
    directory_check_pending: bool,
}

impl RootView {
    pub(in crate::panel) fn check_instance_directories(&mut self, cx: &mut Context<'_, Self>) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        self.invalidate_missed_roots(&paths);
        self.instances
            .begin_directory_check(|check| Self::read_directories(&self.events, paths, check, cx));
    }

    fn read_directories(
        events: &DesktopEvents,
        paths: DataRoot,
        check: DirectoryCheck,
        cx: &Context<'_, Self>,
    ) -> Task<()> {
        let reply = check_directories(events, paths, check);
        cx.spawn(async move |view, cx| {
            let updates = reply.await;
            view.update(cx, |view, cx| view.finish_directory_check(updates, cx))
                .unwrap_or_else(
                    |error| tracing::debug!(%error, "Instance directory check outlived the view"),
                );
        })
    }

    fn finish_directory_check(
        &mut self,
        updates: Result<Vec<DirectoryUpdate>, InstanceReadError>,
        cx: &mut Context<'_, Self>,
    ) {
        let previous = self.selected_instance_id();
        let updates = updates.unwrap_or_else(|error| {
            self.show_operation_error(error.to_string());
            cx.notify();
            Vec::new()
        });
        let (changed, pending) = self.instances.finish_directory_check(updates);
        if changed {
            self.directory_snapshot_changed(previous, cx);
        }
        if pending && self.instances_page_is_open() {
            self.check_instance_directories(cx);
        }
    }
}

impl InstancesState {
    fn begin_directory_check(&mut self, start: impl FnOnce(DirectoryCheck) -> Task<()>) {
        if self.directory_check.is_some() {
            self.directory_check_pending = true;
            return;
        }
        let roots = self
            .roots
            .iter()
            .map(|(root, discovery)| (root.clone(), discovery.directory_snapshot().clone()))
            .collect();
        self.directory_check = Some(start(DirectoryCheck::new(roots)));
    }

    fn finish_directory_check(&mut self, updates: Vec<DirectoryUpdate>) -> (bool, bool) {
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

    /// Forces the next directory check to read `root` again in full.
    pub(super) fn invalidate_root(&mut self, root: &InstanceRoot) {
        if let Some((_, discovery)) = self
            .roots
            .iter_mut()
            .find(|(candidate, _)| candidate == root)
        {
            discovery.invalidate();
        }
    }

    /// Applies one commit's root change, patching a single row when it can.
    pub(super) fn apply_update(&mut self, root: &InstanceRoot, update: RootUpdate) {
        match update {
            RootUpdate::Rescanned(discovery) => {
                self.replace_root(root, Arc::unwrap_or_clone(discovery));
            }
            RootUpdate::Entry { instance, snapshot } => {
                self.replace_entry(root, Arc::unwrap_or_clone(instance), snapshot);
            }
        }
    }

    fn replace_entry(
        &mut self,
        root: &InstanceRoot,
        instance: Instance,
        snapshot: InstanceDirectorySnapshot,
    ) {
        let previous = self
            .selected()
            .map(|entry| (entry.id(), entry.location().directory().to_path_buf()));
        let Some((_, discovery)) = self
            .roots
            .iter_mut()
            .find(|(candidate, _)| candidate == root)
        else {
            return;
        };
        discovery.apply_entry(instance, snapshot);
        self.restore(previous);
    }

    pub(super) fn replace_root(&mut self, root: &InstanceRoot, discovery: InstanceDiscovery) {
        let previous = self
            .selected()
            .map(|entry| (entry.id(), entry.location().directory().to_path_buf()));
        if let Some((_, snapshot)) = self
            .roots
            .iter_mut()
            .find(|(candidate, _)| candidate == root)
        {
            *snapshot = discovery;
            self.restore(previous);
        }
    }

    pub(in crate::panel) fn entries(&self) -> impl Iterator<Item = &Instance> {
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

    pub(in crate::panel) fn find(&self, directory: &Path) -> Option<&Instance> {
        self.entries()
            .find(|entry| entry.location().directory() == directory)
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
            .find(|(root, _)| root == update.root())
            .filter(|(_, snapshot)| update.matches(snapshot))
        else {
            return false;
        };
        *snapshot = update.into_discovery();
        true
    }
}
