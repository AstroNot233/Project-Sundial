// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Projects each registered root's ordered events into the instance list.

use std::collections::HashSet;
use std::num::NonZeroU64;

use axlauncher_core::desktop::bootstrap::DataRoot;
use axlauncher_core::desktop::events::{EventOrigin, EventScope, EventView};
use axlauncher_core::desktop::instance_model::{Instance, InstanceId, InstanceRoot};
use axlauncher_core::desktop::instances::{
    InstanceChange, InstanceCommit, InstanceCommitted, InstanceCreation, InstanceFolderMove,
    InstanceSelectionSlot, InstanceSessionApplied, RootUpdate,
};
use axlauncher_core::desktop::settings::SettingsSnapshot;
use axlauncher_ui::Context;

use super::RootView;
use crate::event_subscriptions::PanelSubscriptions;

type Projection = (
    EventScope,
    NonZeroU64,
    InstanceCommit,
    Option<InstanceSelectionSlot>,
    Option<RootUpdate>,
);

pub(in crate::panel) struct InstanceSubscriptions {
    root: InstanceRoot,
    selected_after: Option<NonZeroU64>,
    last_commit: Option<NonZeroU64>,
    last_scan: Option<NonZeroU64>,
    _subscriptions: PanelSubscriptions,
}

impl InstanceSubscriptions {
    /// The newest version this projection has seen, from a commit or its baseline.
    fn seen(&self) -> Option<NonZeroU64> {
        self.last_commit.max(self.last_scan)
    }

    fn missed_before(&self, version: NonZeroU64) -> bool {
        skips_a_commit(self.seen(), version)
    }

    pub(super) fn record_selection(&mut self, version: Option<NonZeroU64>) {
        self.selected_after = version;
    }

    pub(super) fn record_scan(&mut self, version: Option<NonZeroU64>) {
        self.last_scan = self.last_scan.max(version);
    }
}

impl RootView {
    pub(in crate::panel) fn bind_instance_events(&mut self, cx: &mut Context<'_, Self>) {
        let Some(paths) = self.paths.clone() else {
            self.instance_subscriptions.clear();
            return;
        };
        let mut active = HashSet::new();
        let roots: Vec<_> = SettingsSnapshot::instance_roots(self.settings.as_ref()).collect();
        for root in roots {
            let scope = root.scope(&paths, &self.events);
            active.insert(scope);
            self.bind_instance_root(root, scope, &paths, cx);
        }
        self.instance_subscriptions
            .retain(|scope, _| active.contains(scope));
    }

    fn bind_instance_root(
        &mut self,
        root: InstanceRoot,
        scope: EventScope,
        paths: &DataRoot,
        cx: &mut Context<'_, Self>,
    ) {
        if self
            .instance_subscriptions
            .get(&scope)
            .is_some_and(|binding| binding.root == root)
        {
            return;
        }
        let binding = self.subscribe_instances(root, scope, paths, cx);
        self.instance_subscriptions.insert(scope, binding);
    }

    fn subscribe_instances(
        &mut self,
        root: InstanceRoot,
        scope: EventScope,
        paths: &DataRoot,
        cx: &mut Context<'_, Self>,
    ) -> InstanceSubscriptions {
        let mut subscriptions = PanelSubscriptions::new(scope);
        subscriptions.subscribe_mapped(
            &self.events,
            "instance-view-commit",
            project,
            Self::instance_committed,
            cx,
        );
        subscriptions.subscribe(
            &self.events,
            "instance-view-selection",
            Self::instance_session_applied,
            cx,
        );
        InstanceSubscriptions {
            selected_after: root.state_version(paths, &self.events),
            root,
            last_commit: None,
            last_scan: None,
            _subscriptions: subscriptions,
        }
    }

    fn instance_committed(
        &mut self,
        (scope, version, commit, selection, update): Projection,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.instance_subscriptions.contains_key(&scope) {
            return;
        }
        if self
            .desktop_instances()
            .is_none_or(|service| service.data_root() != commit.data_root())
        {
            self.check_instance_directories(cx);
            return;
        }
        let Some(binding) = self.instance_subscriptions.get_mut(&scope) else {
            return;
        };
        if Some(version) <= binding.seen() {
            return;
        }
        let missed = binding.missed_before(version);
        binding.last_commit = Some(version);
        let root = binding.root.clone();
        let select_created = Some(version) > binding.selected_after;
        match commit.change() {
            InstanceChange::JavaPreferenceChanged { .. } | InstanceChange::JavaCatalogChanged => {
                self.project_java_commit(commit);
            }
            _ if let Some(update) = update => {
                let refresh_content = refreshes_content(&update, commit.change());
                self.project_root_commit(&root, commit, selection, select_created, update);
                self.after_root_commit(&root, commit.change(), refresh_content, cx);
            }
            _ => {}
        }
        if missed {
            self.instances.invalidate_root(&root);
            self.check_instance_directories(cx);
        }
        cx.notify();
    }

    /// Marks roots whose committed version moved past the last delivered commit.
    ///
    /// Storage is the truth: a missed commit leaves a version gap that a full
    /// re-read closes, even when no later commit arrives to reveal it.
    pub(super) fn invalidate_missed_roots(&mut self, paths: &DataRoot) {
        let missed: Vec<_> = self
            .instance_subscriptions
            .values()
            .filter(|binding| binding.root.state_version(paths, &self.events) > binding.seen())
            .map(|binding| binding.root.clone())
            .collect();
        for root in missed {
            self.instances.invalidate_root(&root);
        }
    }

    fn after_root_commit(
        &mut self,
        root: &InstanceRoot,
        change: InstanceChange,
        refresh_content: bool,
        cx: &mut Context<'_, Self>,
    ) {
        self.sync_modpack_context(cx);
        self.refresh_java_after_folder_change(root, change, cx);
        if refresh_content {
            self.defer_content_index(cx);
        }
    }

    fn refresh_java_after_folder_change(
        &self,
        root: &InstanceRoot,
        change: InstanceChange,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(
            change,
            InstanceChange::Renamed {
                folder: Some(_),
                ..
            } | InstanceChange::Removed(_)
        ) && matches!(root, InstanceRoot::Minecraft(_))
        {
            self.java.update(cx, |panel, cx| panel.refresh(cx));
        }
    }

    fn project_java_commit(&mut self, commit: InstanceCommit) {
        if self
            .desktop_instances()
            .is_some_and(|service| commit.data_root() == service.data_root())
            && commit
                .instance()
                .is_none_or(|instance| Some(instance) == self.selected_instance_id())
        {
            #[cfg(feature = "dev-tools")]
            self.invalidate_inspection();
        }
    }

    fn project_root_commit(
        &mut self,
        root: &InstanceRoot,
        commit: InstanceCommit,
        selection: Option<InstanceSelectionSlot>,
        select_created: bool,
        update: RootUpdate,
    ) {
        let relevant = self
            .instances
            .selected()
            .is_none_or(|entry| entry.location().belongs_to(root));
        let old = self.selected_instance_id();
        let moved = relevant
            .then(|| self.selected_folder_move(commit.change()))
            .flatten();
        self.instances.apply_update(root, update);
        if !relevant {
            return;
        }
        if let Some(moved) = moved {
            self.select_moved(commit.instance(), |path| moved.moved_to(path));
        }
        let origin = if let InstanceChange::Created(source) = commit.change() {
            self.instance_created(source, commit.instance(), select_created);
            EventOrigin::User
        } else {
            EventOrigin::System
        };
        let next = self.selected_instance_id();
        let applied = selection.is_some_and(|slot| slot.applied(old, next, origin));
        if matches!(commit.change(), InstanceChange::Installed)
            || !applied
            || self
                .instances
                .selected()
                .is_some_and(|entry| !entry.location().belongs_to(root))
        {
            #[cfg(feature = "dev-tools")]
            self.invalidate_inspection();
        }
    }

    fn instance_created(&mut self, source: InstanceCreation, id: Option<InstanceId>, select: bool) {
        let Some(entry) = id.and_then(|id| self.instances.entries().find(|entry| entry.id() == id))
        else {
            return;
        };
        let message =
            (source == InstanceCreation::Modpack).then(|| format!("Installed {}", entry.name()));
        if select {
            let directory = entry.location().directory().to_path_buf();
            self.instances.select(&directory);
        }
        if let Some(message) = message {
            self.show_operation_success(message);
        }
    }

    fn instance_session_applied(
        &mut self,
        event: &EventView<InstanceSessionApplied>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(paths) = &self.paths else {
            return;
        };
        let selected = self.instances.selected();
        let root = self.selected_root();
        if root.scope(paths, &self.events) == event.scope()
            && selected.map(Instance::id) == event.payload().selected()
        {
            #[cfg(feature = "dev-tools")]
            self.invalidate_inspection();
            cx.notify();
        }
    }

    fn selected_folder_move(&self, change: InstanceChange) -> Option<InstanceFolderMove> {
        let InstanceChange::Renamed {
            folder: Some(moved),
            ..
        } = change
        else {
            return None;
        };
        let selected = self.instances.selected()?;
        moved
            .moved_from(selected.location().directory())
            .then_some(moved)
    }

    fn select_moved(
        &mut self,
        id: Option<InstanceId>,
        matches_folder: impl Fn(&std::path::Path) -> bool,
    ) {
        let target = self
            .instances
            .entries()
            .find(|entry| Some(entry.id()) == id && matches_folder(entry.location().directory()))
            .map(|entry| entry.location().directory().to_path_buf());
        if let Some(target) = target {
            self.instances.select(&target);
        }
    }
}

/// Whether `version` skips a commit after the newest one already `seen`.
fn skips_a_commit(seen: Option<NonZeroU64>, version: NonZeroU64) -> bool {
    version.get() > seen.map_or(0, NonZeroU64::get) + 1
}

/// Whether a commit can change what the content index shows.
///
/// A display name or heap edit patches one row and leaves its content alone.
fn refreshes_content(update: &RootUpdate, change: InstanceChange) -> bool {
    !matches!(update, RootUpdate::Entry { .. })
        || !matches!(
            change,
            InstanceChange::HeapChanged(_)
                | InstanceChange::Renamed {
                    display_name_changed: true,
                    folder: None,
                }
        )
}

fn project(event: &EventView<InstanceCommitted>) -> Option<Projection> {
    Some((
        event.scope(),
        event.state_version()?,
        event.payload().commit(),
        event.payload().take_selection_slot(),
        event.payload().update(),
    ))
}

#[cfg(test)]
#[path = "../../../../../tests/frontend/app/src/panel/instances/changes.rs"]
mod tests;
