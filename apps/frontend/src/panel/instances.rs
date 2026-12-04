// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Profile discovery, selection and desktop actions.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axlauncher_core::desktop::settings::SettingsSnapshot;
use axlauncher_core::desktop::{
    instance_model::{Instance, InstanceId, InstanceRoot},
    instance_settings::{self, EditCancellation, InstanceHeap, InstanceTarget},
    instances::DesktopInstances,
    launching::LaunchJob,
};
use axlauncher_core::domain::memory::MaximumHeap;
use axlauncher_core::event::{EventOrigin, EventScope, ReserveError};
use axlauncher_core::storage::DataDir;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Button, Context, Disableable, ElementId, GroupBox, Input,
    IntoElement, Label, Sizable, Task, WeakEntity, Window, h_flex, v_flex,
};

use crate::i18n::{interpolate, tr};

use super::{
    RootView,
    java::{
        InstancePicker,
        memory::{MemoryEditorTarget, open_editor},
    },
    memory_edits::MemoryScope,
};

mod actions;
mod discovery;
pub(super) use discovery::{DirectoryCheck, DirectoryUpdate, InstancesState};
mod changes;
mod content_index;
pub(super) use content_index::{
    ContentFeedback, ContentIndexDebug, OpenContentProject, discover_project,
};
mod folders;
mod instance_row;
pub(super) mod launch;
mod rename;

use instance_row::RowAction;

#[derive(Clone)]
struct InstanceMemoryEdit {
    paths: DataDir,
    scope: MemoryScope,
    target: Arc<InstanceTarget>,
}

pub(super) type InstanceBindings = HashMap<EventScope, changes::InstanceSubscriptions>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum InstanceOperation {
    Install,
    Delete,
    Rename,
    Isolation,
}

#[derive(Default)]
pub(super) struct InstanceOperations(HashMap<PathBuf, InstanceOperation>);

impl InstanceOperations {
    fn is(&self, directory: &Path, operation: InstanceOperation) -> bool {
        self.0.get(directory).copied() == Some(operation)
    }

    fn begin(&mut self, directory: PathBuf, operation: InstanceOperation) {
        self.0.insert(directory, operation);
    }

    fn finish(&mut self, directory: &Path, operation: InstanceOperation) {
        if self.is(directory, operation) {
            self.0.remove(directory);
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/frontend/src/panel/instances.rs"]
mod tests;

impl RootView {
    fn java_write_pending(&self, instance: &Instance, cx: &Context<'_, Self>) -> bool {
        self.java
            .read(cx)
            .write_pending(&super::java::preference_owner(instance))
    }

    pub(super) fn desktop_instances(&self) -> Option<DesktopInstances> {
        Some(DesktopInstances::new(self.paths.clone()?, &self.events))
    }

    pub(super) fn selected_instance_id(&self) -> Option<InstanceId> {
        self.instances.selected().map(Instance::id)
    }

    fn root_for(&self, instance: &Instance) -> InstanceRoot {
        SettingsSnapshot::instance_roots(self.settings.as_ref())
            .find(|root| instance.location().belongs_to(root))
            .unwrap_or(InstanceRoot::Workspace)
    }

    fn selected_root(&self) -> InstanceRoot {
        self.instances
            .selected()
            .map_or(InstanceRoot::Workspace, |entry| self.root_for(entry))
    }

    pub(super) fn publish_instance_selection(
        &self,
        previous: Option<InstanceId>,
        origin: EventOrigin,
    ) -> Result<bool, ReserveError> {
        let Some(paths) = &self.paths else {
            return Ok(false);
        };
        let selected = self.instances.selected();
        let root = self.selected_root();
        let Some(event) = root.prepare_selection(
            paths,
            &self.events,
            previous,
            selected.map(Instance::id),
            origin,
        )?
        else {
            return Ok(false);
        };
        event.applied();
        Ok(true)
    }

    fn instance_folder_is_busy(&self, directory: &Path) -> bool {
        self.instance_operations
            .is(directory, InstanceOperation::Delete)
            || self
                .instance_operations
                .is(directory, InstanceOperation::Rename)
            || self
                .instance_operations
                .is(directory, InstanceOperation::Isolation)
    }

    pub(crate) fn select_instance(&mut self, directory: PathBuf, cx: &mut Context<'_, Self>) {
        if self.instances.is_selected(&directory) {
            return;
        }
        let Some((paths, target)) = self.paths.as_ref().zip(self.instances.find(&directory)) else {
            return;
        };
        // The workspace can report duplicate UUIDs. Their rows still select by directory.
        let root = self.root_for(target);
        let scope = root.scope(paths, &self.events);
        let revision = root.state_version(paths, &self.events);
        let previous = self.selected_instance_id().filter(|id| *id != target.id());
        let event = match root.prepare_selection(
            paths,
            &self.events,
            previous,
            Some(target.id()),
            EventOrigin::User,
        ) {
            Ok(event) => event,
            Err(error) => {
                self.activity.error(error.to_string());
                cx.notify();
                return;
            }
        };
        if !self.instances.select(&directory) {
            return;
        }
        if let Some(subscription) = self.instance_subscriptions.get_mut(&scope) {
            subscription.record_selection(revision);
        }
        if let Some(event) = event {
            event.applied();
        }
        cx.notify();
    }

    pub(super) fn launch_job(&self, entry: &Instance, player_name: String) -> Option<LaunchJob> {
        LaunchJob::for_instance(
            self.paths.as_ref()?,
            entry,
            player_name,
            self.settings.as_ref(),
        )
    }

    fn instance_memory_button(
        &self,
        entry: &Instance,
        cx: &mut Context<'_, Self>,
    ) -> Option<Button> {
        entry.game()?;
        let directory = entry.location().directory().to_path_buf();
        let label = if entry.game().and_then(|game| game.memory()).is_some() {
            tr(cx, "instances.memory.manual")
        } else {
            tr(cx, "instances.memory.global")
        };
        let button =
            Button::new(ElementId::Name(
                format!("instance-memory:{}", directory.display()).into(),
            ))
            .label(label)
            .accessibility_label(interpolate(
                tr(cx, "instances.memory.configure-name"),
                &[("name", entry.name())],
            ))
            .small()
            .disabled(self.instance_folder_is_busy(&directory))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.open_instance_memory(&directory, window, cx)
            }));
        Some(button)
    }

    fn open_instance_memory(
        &mut self,
        directory: &Path,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((entry, paths)) = self.instances.find(directory).zip(self.paths.clone()) else {
            return;
        };
        let Some(target) = InstanceTarget::from_instance(entry, &paths).map(Arc::new) else {
            return;
        };
        let scope = self.memory_edits.scope();
        let expected = entry.game().and_then(|game| game.memory());
        let suggested = self
            .settings
            .as_ref()
            .and_then(|settings| settings.memory().manual_heap())
            .unwrap_or_default();
        let view = cx.weak_entity();
        let edit = InstanceMemoryEdit {
            paths,
            scope,
            target,
        };
        open_editor(
            MemoryEditorTarget::Instance(entry.name().to_owned()),
            expected,
            suggested,
            window,
            cx,
            move |heap, cancel, cx| {
                Self::start_instance_memory_edit(view.clone(), edit.clone(), heap, cancel, cx)
            },
        );
    }

    fn commit_instance_memory_edit(
        &mut self,
        edit: InstanceMemoryEdit,
        heap: Option<MaximumHeap>,
        cancel: Arc<EditCancellation>,
        cx: &mut Context<'_, Self>,
    ) -> Result<Task<Result<(), String>>, String> {
        let InstanceMemoryEdit {
            paths,
            scope,
            target,
        } = edit;
        if self.instance_folder_is_busy(target.directory())
            || !scope.matches(&self.memory_edits.scope())
            || self
                .instances
                .find(target.directory())
                .is_none_or(|entry| !target.matches(entry))
        {
            return Err(tr(cx, "instances.memory.instance-changed").into());
        }
        let choice = heap.map_or(InstanceHeap::Inherit, |heap| {
            InstanceHeap::ManualMib(heap.mib())
        });
        let selected = target.clone();
        let edited = target;
        let events = self.events.clone();
        Ok(self.save_memory(
            scope,
            cancel,
            cx,
            move |cancel| {
                instance_settings::set_instance_heap(&paths, &events, &selected, choice, cancel)
                    .map_err(|error| error.to_string())
            },
            move |view, _, _| view.verify_instance_memory(&edited),
        ))
    }

    fn verify_instance_memory(&self, target: &InstanceTarget) -> Result<(), String> {
        self.instances
            .find(target.directory())
            .filter(|entry| target.matches(entry))
            .map(|_| ())
            .ok_or_else(|| "This instance changed. Reopen the editor to continue.".into())
    }

    fn start_instance_memory_edit(
        view: WeakEntity<Self>,
        edit: InstanceMemoryEdit,
        heap: Option<MaximumHeap>,
        cancel: Arc<EditCancellation>,
        cx: &mut App,
    ) -> Result<Task<Result<(), String>>, String> {
        view.update(cx, |view, cx| {
            view.commit_instance_memory_edit(edit, heap, cancel, cx)
        })
        .map_err(|error| error.to_string())?
    }

    pub(super) fn render_instances(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let danger = cx.theme().danger;
        let has_entries = self.instances.entries().next().is_some();
        GroupBox::new()
            .id("instances")
            .title(
                Label::new(tr(cx, "instances.title"))
                    .text_sm()
                    .text_color(muted),
            )
            .child(
                v_flex()
                    .gap_3()
                    .child(self.modpack.clone())
                    .children(self.instances.issues().enumerate().map(|(index, issue)| {
                        Label::new(issue.to_string())
                            .id(ElementId::named_usize("profile-discovery-issue", index))
                            .text_xs()
                            .text_color(danger)
                    }))
                    .when(
                        !has_entries && self.instances.issues().next().is_none(),
                        |column| {
                            column.child(
                                Label::new(tr(cx, "instances.empty"))
                                    .text_sm()
                                    .text_color(muted),
                            )
                        },
                    )
                    .child(self.profile_creation.clone())
                    .when(
                        has_entries && self.accounts.read(cx).selected().is_none(),
                        |column| column.child(self.offline_player(cx)),
                    )
                    .children(
                        self.instances
                            .entries()
                            .map(|entry| self.render_instance(entry, cx)),
                    ),
            )
            .into_any_element()
    }

    fn render_instance(
        &self,
        entry: &Instance,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let directory = entry.location().directory();
        let selected = self.instances.is_selected(directory);
        let installations = self.installations.get(entry.location().tree().root());
        let row = instance_row::row(
            entry,
            selected,
            installations,
            self.launches.get(directory),
            instance_row::Availability {
                changing_folder: self.instance_folder_is_busy(directory),
                launch_pending: self.account_selection_pending(cx)
                    || self.java_write_pending(entry, cx),
            },
            cx,
            Self::row_listener(entry.location().directory().to_path_buf(), cx),
        );
        v_flex()
            .gap_2()
            .child(row)
            .child(InstancePicker::new(self.java.clone(), entry))
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .children(self.instance_memory_button(entry, cx))
                    .children(self.instance_isolation_button(entry, cx))
                    .children(self.rename_instance_button(entry, cx))
                    .children(self.instance_folder_buttons(entry, cx)),
            )
    }

    fn row_listener(
        directory: PathBuf,
        cx: &Context<'_, Self>,
    ) -> impl Fn(RowAction, &mut App) + Clone + 'static {
        let view = cx.weak_entity();
        move |action, cx| Self::dispatch_row_action(&view, &directory, action, cx)
    }

    fn dispatch_row_action(
        view: &WeakEntity<Self>,
        directory: &Path,
        action: RowAction,
        cx: &mut App,
    ) {
        let _ = view.update(cx, |view, cx| view.handle_row_action(directory, action, cx));
    }

    fn handle_row_action(
        &mut self,
        directory: &Path,
        action: RowAction,
        cx: &mut Context<'_, Self>,
    ) {
        match action {
            RowAction::Select => self.select_instance(directory.to_path_buf(), cx),
            RowAction::Launch => self.launch(directory, cx),
            RowAction::Install => self.install_profile(directory, cx),
        }
    }

    fn install_profile(&mut self, directory: &Path, cx: &mut Context<'_, Self>) {
        let Some(entry) = self.instances.find(directory) else {
            return;
        };
        let Some(profile) = entry.profile() else {
            return self.repair_instance(directory, cx);
        };
        if let Some(game) = profile.game().cloned() {
            self.install_game(directory, &game, cx);
        }
    }

    fn offline_player(&self, cx: &axlauncher_ui::App) -> impl IntoElement + use<> {
        h_flex()
            .gap_3()
            .child(Label::new(tr(cx, "instances.offline-player")).text_sm())
            .child(
                Input::new(&self.player_input)
                    .id("offline-player-name")
                    .aria_label(tr(cx, "instances.offline-player"))
                    .w_48(),
            )
    }
}
