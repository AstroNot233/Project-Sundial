// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;
use std::sync::Arc;

use axlauncher_core::desktop::bootstrap::DataRoot;
use axlauncher_core::desktop::content::{
    ContentClient, ContentEntry, ContentInstance, ContentRefreshEvent, ContentRefreshTerminal,
    DesktopContent, Platform, ProjectRef, RefreshError, RefreshTicket,
};
use axlauncher_core::desktop::content_catalog::Provider;
use axlauncher_core::desktop::events::{DesktopEvents, EventScope, ScopedSubscription};
use axlauncher_core::desktop::instance_model::Instance;
use axlauncher_ui::{
    AnyWindowHandle, AppContext, Context, Entity, EventEmitter, SelectEvent, SelectItem,
    SelectState, SharedString, Task, UniformListScrollHandle, Window,
};

use crate::event_subscriptions::PanelSubscriptions;

mod actions;
mod binding;
mod feedback;
mod reload;
mod selection;
mod toggle;
mod versions;
mod view;

use reload::Revision;

type Picker = Entity<SelectState<Vec<Choice>>>;

struct TerminalWatch {
    ticket: RefreshTicket,
    _registration: ScopedSubscription,
    _task: Task<()>,
}

#[derive(Clone)]
struct Choice {
    label: SharedString,
    directory: PathBuf,
    instance: ContentInstance,
    files_busy: bool,
}

enum PanelError {
    Admission(RefreshError),
    List,
}

pub(in crate::panel) struct OpenContentProject(pub ProjectRef);
pub(in crate::panel) struct ContentFeedback(pub String);
/// Asks the shell to open Discover bound to the panel's instance.
pub(in crate::panel) struct BrowseContent;

impl EventEmitter<OpenContentProject> for ContentIndexDebug {}
impl EventEmitter<ContentFeedback> for ContentIndexDebug {}
impl EventEmitter<BrowseContent> for ContentIndexDebug {}

pub(in crate::panel) fn discover_project(project: &ProjectRef) -> Option<(Provider, String)> {
    let provider = match project.platform()? {
        Platform::Modrinth => Provider::Modrinth,
        Platform::CurseForge => Provider::CurseForge,
    };
    Some((provider, project.id().to_owned()))
}

impl Choice {
    fn from_entry(entry: &Instance, files_busy: bool) -> Option<Self> {
        let instance = entry.content_instance()?;
        Some(Self {
            label: entry.name().to_owned().into(),
            directory: entry.location().directory().to_path_buf(),
            instance,
            files_busy,
        })
    }
}

impl SelectItem for Choice {
    type Value = PathBuf;

    fn title(&self) -> SharedString {
        self.label.clone()
    }
    fn value(&self) -> &PathBuf {
        &self.directory
    }
}

pub(in crate::panel) struct ContentIndexDebug {
    events: DesktopEvents,
    client: ContentClient,
    debug_surface: bool,
    window: AnyWindowHandle,
    data: Option<DataRoot>,
    service: Option<DesktopContent>,
    choices: Vec<Choice>,
    picker: Picker,
    instance: Option<ContentInstance>,
    scope: Option<EventScope>,
    subscriptions: PanelSubscriptions,
    terminal_watch: Option<TerminalWatch>,
    list_task: Option<Task<()>>,
    active: Option<RefreshTicket>,
    progress: Option<ContentRefreshEvent>,
    terminal: Option<ContentRefreshTerminal>,
    entries: Arc<[ContentEntry]>,
    selected: selection::Selection,
    working: bool,
    files_busy: bool,
    table_scroll: UniformListScrollHandle,
    error: Option<PanelError>,
    revision: Revision,
    auto_refresh_pending: bool,
    auto_retry: Option<Task<()>>,
}

impl ContentIndexDebug {
    fn close(&mut self) {
        self.auto_refresh_pending = false;
        self.auto_retry = None;
        self.list_task = None;
        self.terminal_watch = None;
        self.subscriptions.reset();
        self.scope = None;
        self.service = None;
        self.active = None;
        self.progress = None;
        self.terminal = None;
        self.revision.reset();
    }

    pub(in crate::panel) fn new(
        events: DesktopEvents,
        client: ContentClient,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let picker = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        cx.subscribe_in(&picker, window, Self::selected).detach();
        Self {
            events,
            client,
            debug_surface: true,
            window: window.window_handle(),
            data: None,
            service: None,
            choices: Vec::new(),
            picker,
            instance: None,
            scope: None,
            subscriptions: PanelSubscriptions::default(),
            terminal_watch: None,
            list_task: None,
            active: None,
            progress: None,
            terminal: None,
            entries: Arc::default(),
            selected: selection::Selection::default(),
            working: false,
            files_busy: false,
            table_scroll: UniformListScrollHandle::default(),
            error: None,
            revision: Revision::default(),
            auto_refresh_pending: false,
            auto_retry: None,
        }
    }

    fn set_surface(
        &mut self,
        data: Option<DataRoot>,
        choices: Vec<Choice>,
        debug: bool,
        opening: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.debug_surface = debug;
        self.auto_refresh_pending |= opening;
        self.set_inventory(data, choices, window, cx);
    }

    fn set_inventory(
        &mut self,
        data: Option<DataRoot>,
        choices: Vec<Choice>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let previous = self.instance.as_ref().map(ContentInstance::directory);
        let selected = choices
            .iter()
            .find(|choice| Some(choice.directory.as_path()) == previous)
            .or_else(|| choices.first())
            .cloned();
        let same_data = match (&self.data, &data) {
            (Some(previous), Some(current)) => previous.same_content_scope(current),
            (None, None) => true,
            _ => false,
        };
        self.service = data.clone().map(|data| self.client.bind(data));
        self.data = data;
        self.picker.update(cx, |picker, cx| {
            sync_picker(picker, choices.clone(), selected.as_ref(), window, cx)
        });
        self.choices = choices;
        self.bind(selected, same_data, cx);
    }

    fn selected(
        &mut self,
        _: &Picker,
        event: &SelectEvent<Vec<Choice>>,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let SelectEvent::Confirm(Some(directory)) = event else {
            return;
        };
        let instance = self
            .choices
            .iter()
            .find(|choice| &choice.directory == directory)
            .cloned();
        self.auto_refresh_pending = true;
        self.bind(instance, true, cx);
    }

    fn bind(&mut self, choice: Option<Choice>, same_data: bool, cx: &mut Context<'_, Self>) {
        self.files_busy = choice.as_ref().is_some_and(|choice| choice.files_busy);
        let instance = choice.map(|choice| choice.instance);
        if same_data && self.instance == instance {
            self.bind_scope(cx);
            self.follow_running(cx);
            self.reload(0, cx);
            cx.notify();
            return;
        }
        self.subscriptions.reset();
        self.terminal_watch = None;
        self.auto_retry = None;
        self.list_task = None;
        self.active = None;
        self.progress = None;
        self.terminal = None;
        self.entries = Arc::default();
        self.selected.clear();
        self.table_scroll = UniformListScrollHandle::default();
        self.error = None;
        self.revision.reset();
        self.instance = instance;
        self.scope = None;
        self.bind_scope(cx);
        self.follow_running(cx);
        self.reload(0, cx);
        cx.notify();
    }

    fn bind_scope(&mut self, cx: &mut Context<'_, Self>) {
        self.scope = self
            .selection()
            .map(|(service, instance)| service.scope(instance));
        if let Some(scope) = self.scope
            && self.subscriptions.rebind(scope)
        {
            self.subscriptions.subscribe_latest(
                &self.events,
                "content-index-progress",
                Self::sample,
                cx,
            );
            self.subscriptions.subscribe_latest(
                &self.events,
                "content-maintenance-completed",
                Self::maintenance_completed,
                cx,
            );
        }
    }

    fn update_busy(&mut self, choices: Vec<Choice>, cx: &mut Context<'_, Self>) {
        self.files_busy = self.instance.as_ref().is_some_and(|instance| {
            choices
                .iter()
                .any(|choice| choice.instance == *instance && choice.files_busy)
        });
        self.choices = choices;
        cx.notify();
    }

    fn disabled(&self) -> bool {
        self.selection().is_none()
    }
}

fn sync_picker(
    picker: &mut SelectState<Vec<Choice>>,
    choices: Vec<Choice>,
    selected: Option<&Choice>,
    window: &mut Window,
    cx: &mut Context<'_, SelectState<Vec<Choice>>>,
) {
    picker.set_items(choices, window, cx);
    if let Some(choice) = selected {
        picker.set_selected_value(&choice.directory, window, cx);
    }
}

impl ContentIndexDebug {
    /// How many files the panel lists for its instance.
    pub(in crate::panel) fn entry_count(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
#[path = "../../../../../tests/frontend/app/src/panel/instances/content_index.rs"]
mod tests;
