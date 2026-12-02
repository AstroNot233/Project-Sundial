// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Profile discovery, selection and desktop actions.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axlauncher_core::desktop::{
    instance_settings::{self, EditCancellation, InstanceHeap, InstanceTarget},
    instances::DesktopInstances,
    launching::LaunchJob,
};
use axlauncher_core::domain::memory::MaximumHeap;
use axlauncher_core::event::{EventOrigin, ReserveError};
use axlauncher_core::state::profile::{DiscoveredProfile, ProfileDiscovery, discover};
use axlauncher_core::storage::{DataDir, DataPath};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Button, Context, Disableable, ElementId, GroupBox, Input,
    IntoElement, Label, Sizable, Task, WeakEntity, Window, h_flex, v_flex,
};

use crate::i18n::{interpolate, tr};
use crate::installations::Installation;

use super::{
    RootView,
    java::{
        InstancePicker,
        memory::{MemoryEditorTarget, open_editor},
    },
    memory_edits::MemoryScope,
};

mod actions;
mod changes;
mod content_index;
pub(super) use content_index::{
    ContentFeedback, ContentIndexDebug, OpenContentProject, discover_project,
};
mod folders;
mod instance_row;
pub(super) mod launch;
mod rename;
mod upgrade;

use instance_row::RowAction;

#[derive(Clone)]
struct InstanceMemoryEdit {
    paths: DataDir,
    scope: MemoryScope,
    target: Arc<InstanceTarget>,
}

pub(super) struct InstancesState {
    discovered: ProfileDiscovery,
    selected: Option<PathBuf>,
    installing: HashSet<PathBuf>,
    deleting: HashSet<PathBuf>,
    renaming: HashSet<PathBuf>,
    subscriptions: Option<changes::InstanceSubscriptions>,
    selected_after: u64,
    last_commit: u64,
}

impl InstancesState {
    pub(super) fn new(discovered: ProfileDiscovery) -> Self {
        let selected = discovered
            .instances
            .first()
            .map(|entry| entry.directory.clone());
        Self {
            discovered,
            selected,
            installing: HashSet::new(),
            deleting: HashSet::new(),
            renaming: HashSet::new(),
            subscriptions: None,
            selected_after: 0,
            last_commit: 0,
        }
    }

    pub(super) fn replace(&mut self, discovered: ProfileDiscovery, preserve_selection: bool) {
        let previous = self.selected().filter(|_| preserve_selection);
        let selected = previous.and_then(|entry| find_previous(&discovered.instances, entry));
        self.selected = selected
            .or_else(|| discovered.instances.first())
            .map(|entry| entry.directory.clone());
        self.discovered = discovered;
    }

    pub(super) fn refresh_for(&mut self, current: Option<&DataDir>, job: &DataDir) -> bool {
        let instances = job.path(DataPath::Profiles);
        if current.map(|paths| paths.path(DataPath::Profiles)) != Some(instances) {
            return false;
        }
        self.replace(discover(instances), true);
        true
    }

    pub(super) fn selected(&self) -> Option<&DiscoveredProfile> {
        self.find(self.selected.as_deref()?)
    }

    pub(super) fn select(&mut self, directory: &Path) -> bool {
        if self.selected.as_deref() == Some(directory) || self.find(directory).is_none() {
            return false;
        }
        self.selected = Some(directory.to_path_buf());
        true
    }

    pub(super) fn find(&self, directory: &Path) -> Option<&DiscoveredProfile> {
        self.discovered
            .instances
            .iter()
            .find(|entry| entry.directory == directory)
    }

    fn find_by_id(&self, id: &str) -> Option<&DiscoveredProfile> {
        self.discovered
            .instances
            .iter()
            .find(|entry| entry.profile.id() == id)
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/frontend/src/panel/instances.rs"]
mod tests;

fn find_previous<'a>(
    entries: &'a [DiscoveredProfile],
    previous: &DiscoveredProfile,
) -> Option<&'a DiscoveredProfile> {
    let mut same_id = entries
        .iter()
        .filter(|entry| entry.profile.id() == previous.profile.id());
    let first = same_id.next()?;
    if first.directory == previous.directory || same_id.clone().next().is_none() {
        return Some(first);
    }
    same_id.find(|entry| entry.directory == previous.directory)
}

impl RootView {
    pub(super) fn desktop_instances(&self) -> Option<DesktopInstances> {
        Some(DesktopInstances::new(self.paths.clone()?, &self.events))
    }

    pub(super) fn selected_instance_id(&self) -> Option<String> {
        self.instances
            .selected()
            .map(|entry| entry.profile.id().to_owned())
    }

    pub(super) fn publish_instance_selection(
        &self,
        previous: Option<&str>,
        origin: EventOrigin,
    ) -> Result<bool, ReserveError> {
        let Some(instances) = self.desktop_instances() else {
            return Ok(false);
        };
        let selected = self.instances.selected().map(|entry| entry.profile.id());
        let Some(event) = instances.prepare_selection(previous, selected, origin)? else {
            return Ok(false);
        };
        event.applied();
        Ok(true)
    }

    fn instance_folder_is_busy(&self, directory: &Path) -> bool {
        self.instances.deleting.contains(directory) || self.instances.renaming.contains(directory)
    }

    pub(crate) fn select_instance(&mut self, directory: PathBuf, cx: &mut Context<'_, Self>) {
        if self.instances.selected.as_deref() == Some(&directory) {
            return;
        }
        let Some((service, target)) = self
            .desktop_instances()
            .zip(self.instances.find(&directory))
        else {
            return;
        };
        // Discovery can report duplicate UUIDs. The two rows still select different folders.
        let previous = self
            .instances
            .selected()
            .map(|entry| entry.profile.id())
            .filter(|id| *id != target.profile.id());
        let event =
            match service.prepare_selection(previous, Some(target.profile.id()), EventOrigin::User)
            {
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
        self.instances.selected_after = service.revision();
        if let Some(event) = event {
            event.applied();
        }
        cx.notify();
    }

    pub(super) fn launch_job(
        &self,
        entry: &DiscoveredProfile,
        player_name: String,
    ) -> Option<LaunchJob> {
        LaunchJob::for_profile(
            self.paths.as_ref()?,
            entry,
            player_name,
            self.settings.as_ref(),
        )
    }

    fn instance_memory_button(
        &self,
        entry: &DiscoveredProfile,
        cx: &mut Context<'_, Self>,
    ) -> Option<Button> {
        entry.profile.game()?;
        let directory = entry.directory.clone();
        let label = if entry.profile.memory().is_some() {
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
                &[("name", &entry.profile.instance.name)],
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
        let target = Arc::new(InstanceTarget::new(entry, &paths));
        let scope = self.memory_edits.scope();
        let expected = entry.profile.memory();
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
            MemoryEditorTarget::Instance(entry.profile.instance.name.clone()),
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
                .is_none_or(|entry| entry.profile.id() != target.id())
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
            .filter(|entry| entry.profile.id() == target.id())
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
        let profiles = &self.instances.discovered;
        let installations = self
            .paths
            .as_ref()
            .and_then(|data| self.installations.get(data.game().root()));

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
                    .children(profiles.issues.iter().enumerate().map(|(index, issue)| {
                        Label::new(issue.to_string())
                            .id(ElementId::named_usize("profile-discovery-issue", index))
                            .text_xs()
                            .text_color(danger)
                    }))
                    .when(
                        profiles.instances.is_empty() && profiles.issues.is_empty(),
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
                        !profiles.instances.is_empty()
                            && self.accounts.read(cx).selected().is_none(),
                        |column| column.child(self.offline_player(cx)),
                    )
                    .children(
                        profiles
                            .instances
                            .iter()
                            .map(|entry| self.render_instance(entry, installations, cx)),
                    ),
            )
            .into_any_element()
    }

    fn render_instance(
        &self,
        entry: &DiscoveredProfile,
        installations: Option<&HashMap<String, Installation>>,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let selected = self.instances.selected.as_ref() == Some(&entry.directory);
        let row = instance_row::row(
            entry,
            selected,
            installations,
            self.launches.get(&entry.directory),
            instance_row::Availability {
                changing_folder: self.instance_folder_is_busy(&entry.directory),
                launch_pending: self.account_selection_pending(cx)
                    || self.java_write_pending(entry.profile.id(), cx),
            },
            cx,
            Self::row_listener(entry.directory.clone(), cx),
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
                    .children(self.instance_upgrade_button(entry, cx))
                    .child(self.rename_instance_button(entry, cx))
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
        let Some(game) = self
            .instances
            .find(directory)
            .and_then(|entry| entry.profile.game())
        else {
            return;
        };
        let game = game.clone();
        self.install_game(directory, &game, cx);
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
