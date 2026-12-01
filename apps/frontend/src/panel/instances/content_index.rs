// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::{Instant, SystemTime};

use axlauncher_core::desktop::content::{
    ContentEntry, ContentInstance, ContentList, ContentRefreshEvent, ContentRefreshTerminal,
    DesktopContent, Platform, ProjectRef, RefreshError, RefreshMode, RefreshTicket,
};
use axlauncher_core::desktop::content_catalog::Provider;
use axlauncher_core::desktop::events::DesktopEvents;
use axlauncher_core::event::{EventEnvelope, EventScope};
use axlauncher_core::state::profile::DiscoveredProfile;
use axlauncher_core::storage::DataDir;
use axlauncher_ui::{
    AnyWindowHandle, AppContext, AsyncApp, Context, Entity, EventEmitter, SelectEvent, SelectItem,
    SelectState, SharedString, Task, UniformListScrollHandle, WeakEntity, Window,
};

use crate::event_subscriptions::{PanelSubscriptions, subscribe_event};

use super::RootView;

mod actions;
mod selection;
mod toggle;
mod versions;
mod view;

type Picker = Entity<SelectState<Vec<Choice>>>;

#[derive(Clone)]
struct Choice {
    label: SharedString,
    directory: PathBuf,
    instance: ContentInstance,
    files_busy: bool,
    modpack: bool,
}

enum PanelError {
    Admission(RefreshError),
    List,
}

pub(in crate::panel) struct OpenContentProject(pub ProjectRef);
pub(in crate::panel) struct ContentFeedback(pub String);

impl EventEmitter<OpenContentProject> for ContentIndexDebug {}
impl EventEmitter<ContentFeedback> for ContentIndexDebug {}

pub(in crate::panel) fn discover_project(project: &ProjectRef) -> Option<(Provider, String)> {
    let provider = match project.platform()? {
        Platform::Modrinth => Provider::Modrinth,
        Platform::CurseForge => Provider::CurseForge,
    };
    Some((provider, project.id().to_owned()))
}

impl Choice {
    fn from_entry(entry: &DiscoveredProfile, files_busy: bool) -> Self {
        Self {
            label: entry.profile.instance.name.clone().into(),
            directory: entry.directory.clone(),
            instance: ContentInstance::new(entry),
            files_busy,
            modpack: entry.profile.source.is_some(),
        }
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
    window: AnyWindowHandle,
    service: Option<DesktopContent>,
    choices: Vec<Choice>,
    picker: Picker,
    instance: Option<ContentInstance>,
    scope: Option<EventScope>,
    subscriptions: PanelSubscriptions,
    terminal_watch: Option<Task<()>>,
    list_task: Option<Task<()>>,
    active: Option<RefreshTicket>,
    progress: Option<ContentRefreshEvent>,
    terminal: Option<ContentRefreshTerminal>,
    entries: Arc<[ContentEntry]>,
    selected: selection::Selection,
    working: bool,
    files_busy: bool,
    modpack: bool,
    table_scroll: UniformListScrollHandle,
    error: Option<PanelError>,
    revision: Revision,
}

#[derive(Default)]
struct Revision {
    generation: u64,
    requested: u64,
}

impl Revision {
    fn request(&mut self, requested: u64) -> Option<u64> {
        if requested != 0 && requested <= self.requested {
            return None;
        }
        self.requested = self.requested.max(requested);
        self.generation += 1;
        Some(self.generation)
    }

    fn accepts(&self, generation: u64, list: &ContentList) -> bool {
        generation == self.generation && list.revision >= self.requested
    }
}

impl RootView {
    pub(in crate::panel) fn defer_content_index(&self, cx: &mut Context<'_, Self>) {
        if !self.debug_page_is_open() {
            return;
        }
        let window = self.content_index.read(cx).window;
        let panel = self.content_index.clone();
        let choices = self.content_index_choices();
        let data = self.paths.clone();
        let _ = cx.update_window(window, |_, window, cx| {
            update_inventory(&panel, data, choices, window, cx);
        });
    }

    pub(in crate::panel) fn sync_content_index(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let choices = self.content_index_choices();
        let data = self.paths.clone();
        update_inventory(&self.content_index, data, choices, window, cx);
    }

    fn content_index_choices(&self) -> Vec<Choice> {
        self.instances
            .discovered
            .instances
            .iter()
            .map(|entry| Choice::from_entry(entry, self.instance_files_busy(&entry.directory)))
            .collect()
    }

    pub(in crate::panel) fn sync_content_busy(&self, cx: &mut Context<'_, Self>) {
        let choices = self.content_index_choices();
        self.content_index
            .update(cx, |panel, cx| panel.update_busy(choices, cx));
    }
}

fn update_inventory(
    panel: &Entity<ContentIndexDebug>,
    data: Option<DataDir>,
    choices: Vec<Choice>,
    window: &mut Window,
    cx: &mut axlauncher_ui::App,
) {
    panel.update(cx, |panel, cx| {
        panel.set_inventory(data, choices, window, cx)
    });
}

impl ContentIndexDebug {
    pub(in crate::panel) fn new(
        events: DesktopEvents,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let picker = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        cx.subscribe_in(&picker, window, Self::selected).detach();
        Self {
            events,
            window: window.window_handle(),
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
            modpack: false,
            table_scroll: UniformListScrollHandle::default(),
            error: None,
            revision: Revision::default(),
        }
    }

    fn set_inventory(
        &mut self,
        data: Option<DataDir>,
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
        self.service = data.map(|data| DesktopContent::new(data, &self.events));
        self.picker.update(cx, |picker, cx| {
            sync_picker(picker, choices.clone(), selected.as_ref(), window, cx)
        });
        self.choices = choices;
        self.bind(selected, cx);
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
        self.bind(instance, cx);
    }

    fn bind(&mut self, choice: Option<Choice>, cx: &mut Context<'_, Self>) {
        self.files_busy = choice.as_ref().is_some_and(|choice| choice.files_busy);
        self.modpack = choice.as_ref().is_some_and(|choice| choice.modpack);
        let instance = choice.map(|choice| choice.instance);
        self.subscriptions.reset();
        self.terminal_watch = None;
        self.list_task = None;
        self.active = None;
        self.progress = None;
        self.terminal = None;
        self.entries = Arc::default();
        self.selected.clear();
        self.table_scroll = UniformListScrollHandle::default();
        self.error = None;
        self.revision = Revision::default();
        self.scope = self
            .service
            .as_ref()
            .zip(instance.as_ref())
            .map(|(service, instance)| service.scope(instance));
        self.instance = instance;
        if let Some(scope) = self.scope {
            self.subscriptions.rebind(scope);
            self.subscriptions.subscribe_latest(
                &self.events,
                "content-index-progress",
                Self::sample,
                cx,
            );
        }
        self.follow_running(cx);
        self.reload(0, cx);
        cx.notify();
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

    fn follow_running(&mut self, cx: &mut Context<'_, Self>) {
        let Some((service, instance)) = self.selection() else {
            return;
        };
        if let Some(ticket) = service.running(instance) {
            self.watch(ticket, cx);
        }
    }

    fn selection(&self) -> Option<(&DesktopContent, &ContentInstance)> {
        self.service.as_ref().zip(self.instance.as_ref())
    }

    fn refresh(&mut self, mode: RefreshMode, cx: &mut Context<'_, Self>) {
        let Some((service, instance)) = self.selection() else {
            return;
        };
        let ticket = service.refresh(instance, mode);
        self.error = None;
        self.terminal = None;
        match ticket {
            Ok(ticket) => self.watch(ticket, cx),
            Err(error) => self.error = Some(PanelError::Admission(error)),
        }
        cx.notify();
    }

    fn watch(&mut self, ticket: RefreshTicket, cx: &mut Context<'_, Self>) {
        if self.active == Some(ticket) {
            return;
        }
        let (registration, mut settled) = subscribe_event::<ContentRefreshTerminal>(
            &self.events,
            ticket.terminal,
            "content-index-terminal",
        );
        self.active = Some(ticket);
        self.terminal_watch = Some(cx.spawn(async move |panel, cx| {
            let _registration = registration;
            apply_terminal(panel, cx, ticket, settled.recv().await);
        }));
        if self
            .selection()
            .and_then(|(service, instance)| service.running(instance))
            != Some(ticket)
        {
            self.active = None;
            self.reload(0, cx);
        }
    }

    fn sample(&mut self, event: &EventEnvelope<ContentRefreshEvent>, cx: &mut Context<'_, Self>) {
        let sample = *event.payload();
        if self.scope != Some(event.metadata().scope) || sample.revision <= self.revision.requested
        {
            return;
        }
        if self.active.is_none() {
            self.follow_running(cx);
        }
        if self.active.map(|ticket| ticket.terminal) != Some(sample.terminal) {
            return;
        }
        self.progress = Some(sample);
        self.reload(sample.revision, cx);
        cx.notify();
    }

    fn settled(
        &mut self,
        ticket: RefreshTicket,
        terminal: ContentRefreshTerminal,
        cx: &mut Context<'_, Self>,
    ) {
        if self.scope != Some(terminal.subject)
            || self.active.is_some_and(|active| active != ticket)
        {
            return;
        }
        self.active = None;
        self.progress = None;
        self.terminal = Some(terminal);
        self.reload(0, cx);
        cx.notify();
    }

    fn reload(&mut self, revision: u64, cx: &mut Context<'_, Self>) {
        let Some((service, instance)) = self.selection() else {
            return;
        };
        let (service, instance) = (service.clone(), instance.clone());
        let Some(generation) = self.revision.request(revision) else {
            return;
        };
        let request = (generation, revision, Instant::now());
        self.list_task = Some(cx.spawn(async move |panel, cx| {
            let result = service.list(&instance).await;
            let _ = panel.update(cx, |panel, cx| panel.apply_timed_list(request, result, cx));
        }));
    }

    fn apply_timed_list(
        &mut self,
        request: (u64, u64, Instant),
        result: Result<ContentList, axlauncher_core::desktop::content::ContentError>,
        cx: &mut Context<'_, Self>,
    ) {
        let (generation, requested, started) = request;
        if content_timing_enabled() {
            let list = result.as_ref().ok();
            let returned = list.map(|list| list.revision);
            let refresh = list
                .and_then(|list| list.refresh)
                .map(|ticket| ticket.terminal);
            let accepted = list.is_some_and(|list| self.revision.accepts(generation, list));
            self.apply_list(generation, result, cx);
            let disabled = self.entries.iter().filter(|entry| !entry.enabled).count();
            eprintln!(
                "[content-timing] phase=ui.list elapsed_ms={} requested_revision={requested} returned_revision={returned:?} refresh={refresh:?} accepted={accepted} disabled={disabled}",
                started.elapsed().as_millis()
            );
        } else {
            self.apply_list(generation, result, cx);
        }
    }

    fn apply_list(
        &mut self,
        generation: u64,
        result: Result<ContentList, axlauncher_core::desktop::content::ContentError>,
        cx: &mut Context<'_, Self>,
    ) {
        if generation != self.revision.generation {
            return;
        }
        match result {
            Ok(list) if self.revision.accepts(generation, &list) => {
                self.selected.prune(&list.entries);
                self.entries = list.entries.into();
            }
            Err(_) => self.error = Some(PanelError::List),
            _ => return,
        }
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

fn apply_terminal(
    panel: WeakEntity<ContentIndexDebug>,
    cx: &mut AsyncApp,
    ticket: RefreshTicket,
    event: Option<EventEnvelope<ContentRefreshTerminal>>,
) {
    if let Some(event) = event {
        if content_timing_enabled() {
            let elapsed = SystemTime::now().duration_since(event.metadata().occurred_at);
            eprintln!(
                "[content-timing] phase=ui.refresh_terminal ticket={:?} elapsed_ms={:?} revision={}",
                ticket.terminal,
                elapsed.ok().map(|delay| delay.as_millis()),
                event.payload().revision,
            );
        }
        let _ = panel.update(cx, |panel, cx| panel.settled(ticket, *event.payload(), cx));
    }
}

fn content_timing_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var_os("AXLAUNCHER_CONTENT_TIMING").is_some_and(|value| value == "1")
    })
}

#[cfg(test)]
#[path = "../../../../../tests/apps/frontend/src/panel/instances/content_index.rs"]
mod tests;
