// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Projects committed changes and session selections into the active instance view.

use axlauncher_core::desktop::instances::{
    InstanceChange, InstanceCommit, InstanceCommitted, InstanceCreation, InstanceFolderMove,
    InstanceSelectionSlot, InstanceSessionApplied,
};
use axlauncher_core::event::{EventEnvelope, EventOrigin, EventScope};
use axlauncher_ui::Context;

use super::RootView;
use crate::event_subscriptions::{EventSubscription, subscribe_mapped};

type Projection = (EventScope, InstanceCommit, Option<InstanceSelectionSlot>);

pub(super) struct InstanceSubscriptions {
    scope: EventScope,
    _committed: EventSubscription,
    _selection: EventSubscription,
}

impl RootView {
    pub(in crate::panel) fn bind_instance_events(&mut self, cx: &mut Context<'_, Self>) {
        let current = self.desktop_instances().map(|service| service.scope());
        if current
            == self
                .instances
                .subscriptions
                .as_ref()
                .map(|events| events.scope)
        {
            return;
        }
        self.instances.subscriptions = self.desktop_instances().map(|service| {
            self.instances.last_commit = 0;
            self.instances.selected_after = service.revision();
            InstanceSubscriptions {
                scope: service.scope(),
                _committed: EventSubscription::from_channel(
                    subscribe_mapped(
                        &self.events,
                        service.scope(),
                        "instance-view-commit",
                        project,
                    ),
                    Self::instance_committed,
                    cx,
                ),
                _selection: EventSubscription::new(
                    &self.events,
                    service.scope(),
                    "instance-view-selection",
                    Self::instance_session_applied,
                    cx,
                ),
            }
        });
    }

    fn instance_committed(
        &mut self,
        (scope, commit, selection): Projection,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(service) = self.desktop_instances() else {
            return;
        };
        if scope != service.scope() || commit.revision() <= self.instances.last_commit {
            return;
        }
        self.instances.last_commit = commit.revision();
        match commit.change() {
            InstanceChange::JavaPreferenceChanged { .. } | InstanceChange::JavaCatalogChanged => {
                self.project_java_commit(commit, service.data_root());
            }
            _ => self.project_profile_commit(commit, selection, cx),
        }
        cx.notify();
    }

    fn project_java_commit(
        &mut self,
        commit: InstanceCommit,
        root: axlauncher_core::desktop::events::RootScope,
    ) {
        let selected = self
            .instances
            .selected()
            .and_then(|entry| entry.profile.id().parse().ok());
        if commit.data_root() == root
            && commit
                .instance()
                .is_none_or(|instance| Some(instance) == selected)
        {
            self.invalidate_inspection();
        }
    }

    fn project_profile_commit(
        &mut self,
        commit: InstanceCommit,
        selection: Option<InstanceSelectionSlot>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let old = self.selected_instance_id();
        let moved = self.selected_folder_move(commit.change());
        self.instances.refresh_for(Some(&paths), &paths);
        if let Some(moved) = moved {
            self.select_moved(old.as_deref(), |path| moved.moved_to(path));
        }
        let origin = if let InstanceChange::Created(source) = commit.change() {
            self.profile_created(source, commit, &paths, cx);
            EventOrigin::User
        } else {
            EventOrigin::System
        };
        let next = self.instances.selected().map(|entry| entry.profile.id());
        let applied = selection.is_some_and(|slot| slot.applied(old.as_deref(), next, origin));
        if !applied {
            self.invalidate_inspection();
        }
    }

    fn profile_created(
        &mut self,
        source: InstanceCreation,
        commit: InstanceCommit,
        paths: &axlauncher_core::storage::DataDir,
        cx: &mut Context<'_, Self>,
    ) {
        let id = commit.instance().expect("created profile ID").to_string();
        let entry = self.instances.find_by_id(&id);
        if source == InstanceCreation::Modpack
            && let Some(entry) = entry
        {
            self.activity
                .success(format!("Installed {}", entry.profile.instance.name));
        }
        if commit.revision() > self.instances.selected_after
            && let Some(entry) = entry
        {
            let directory = entry.directory.clone();
            self.instances.select(&directory);
        }
        if source == InstanceCreation::Modpack
            && self
                .desktop_instances()
                .is_some_and(|service| service.data_root() == commit.data_root())
        {
            self.refresh_java_after_install(paths, cx);
        }
    }

    fn instance_session_applied(
        &mut self,
        event: &EventEnvelope<InstanceSessionApplied>,
        cx: &mut Context<'_, Self>,
    ) {
        if self
            .desktop_instances()
            .is_some_and(|service| service.scope() == event.metadata().scope)
        {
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
        moved.moved_from(&selected.directory).then_some(moved)
    }

    fn select_moved(
        &mut self,
        instance: Option<&str>,
        matches_folder: impl Fn(&std::path::Path) -> bool,
    ) {
        if let Some(entry) =
            self.instances.discovered.instances.iter().find(|entry| {
                Some(entry.profile.id()) == instance && matches_folder(&entry.directory)
            })
        {
            let directory = entry.directory.clone();
            self.instances.select(&directory);
        }
    }
}

fn project(event: &EventEnvelope<InstanceCommitted>) -> Option<Projection> {
    Some((
        event.metadata().scope,
        event.payload().commit(),
        event.payload().take_selection_slot(),
    ))
}

#[cfg(test)]
#[path = "../../../../../tests/apps/frontend/src/panel/instances/changes.rs"]
mod tests;
