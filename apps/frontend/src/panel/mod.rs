// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The desktop workspace and state shared across its pages.

use std::collections::HashMap;
use std::path::PathBuf;

use axlauncher_core::desktop::events::DesktopEvents;
use axlauncher_core::desktop::sources::{DownloadOptions, fallen_proxy};
use axlauncher_core::event::EventOrigin;
use axlauncher_core::launch::plan::Session;
use axlauncher_core::network_spi::ServiceHost;
use axlauncher_core::state::{SettingsData, SettingsOrigin, ThemeChoice};
use axlauncher_core::storage::{DataDir, DataPath};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{Context, Entity, InputEvent, InputState, Task, Window};

use crate::content_debug::ContentDebug;
use crate::discover::Discover;
use crate::event_subscriptions::PanelSubscriptions;
use crate::installations::Installation;
use crate::launches::Launch;
use crate::modpacks::{ImportEvent, ModpackImport};
use crate::{Loaded, Startup, load_at, palette_for};

pub(crate) mod accounts;
mod activity;
mod download_debug;
mod environment;
mod instances;
mod java;
mod memory_edits;
mod profile_creation;
mod service_sources;
mod shell;

const DEFAULT_PLAYER: &str = "Player";

pub(crate) struct RootView {
    page: shell::Page,
    sidebar_collapsed: bool,
    events: DesktopEvents,
    paths: Option<DataDir>,
    notice: Option<String>,
    settings: Option<SettingsData>,
    origin: Option<SettingsOrigin>,
    theme: ThemeChoice,
    root_input: Entity<InputState>,
    workspace_input: Entity<InputState>,
    root_editing: bool,
    player_input: Entity<InputState>,
    accounts: Entity<accounts::AccountsPanel>,
    profile_creation: Entity<profile_creation::ProfileCreation>,
    instances: instances::InstancesState,
    instance_operations: instances::InstanceOperations,
    instance_subscriptions: instances::InstanceBindings,
    java: Entity<java::JavaPanel>,
    modpack: Entity<ModpackImport>,
    download_debug: Entity<download_debug::DownloadDebug>,
    content_debug: Entity<ContentDebug>,
    content_index: Entity<instances::ContentIndexDebug>,
    discover: Entity<Discover>,
    download_sources: service_sources::DownloadSources,
    inspection: instances::launch::Inspection,
    memory_edits: memory_edits::MemoryEdits,
    installations: HashMap<PathBuf, HashMap<String, Installation>>,
    launches: HashMap<PathBuf, (String, Launch)>,
    game_language: environment::GameLanguageField,
    environment_feedback: environment::EnvironmentFeedback,
    language_picker: environment::LanguagePicker,
    activity: activity::ActivityLog,
    account_events: PanelSubscriptions,
    install_watchers: HashMap<PathBuf, Task<()>>,
    launch_watchers: HashMap<PathBuf, Task<()>>,
}

impl RootView {
    pub(crate) fn new(startup: Startup, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let Startup {
            palette: _,
            loaded,
            instances,
            events,
        } = startup;
        let root_input = Self::new_root_input(loaded.paths.as_ref(), window, cx);
        let workspace_input = Self::new_workspace_input(loaded.settings.as_ref(), window, cx);
        let player_input = cx.new(|cx| InputState::new(window, cx).placeholder(DEFAULT_PLAYER));
        let profile_creation = Self::new_profile_creation(&loaded, window, cx);
        let (theme, game_language) = settings_appearance(loaded.settings.as_ref());
        let modpack = Self::new_modpack_import(&loaded, window, cx);
        let download_debug =
            Self::new_download_debug(loaded.paths.clone(), loaded.settings.as_ref(), window, cx);
        let content_index = Self::new_content_index(events.clone(), window, cx);
        let download_sources = Self::new_download_sources(loaded.settings.as_ref(), window, cx);
        let accounts =
            Self::new_accounts(&loaded, player_input.clone(), events.clone(), window, cx);
        let java = Self::new_java_panel(loaded.paths.clone(), events.clone(), cx);
        let mut view = Self {
            page: shell::Page::Home,
            sidebar_collapsed: false,
            events,
            discover: cx.new(|cx| Discover::new(loaded.paths.clone(), window, cx)),
            game_language: Self::new_game_language_field(game_language, window, cx),
            paths: loaded.paths,
            notice: loaded.notice,
            settings: loaded.settings,
            origin: loaded.origin,
            theme,
            root_input,
            workspace_input,
            root_editing: false,
            player_input,
            accounts,
            profile_creation,
            instances: instances::InstancesState::new(instances),
            instance_operations: instances::InstanceOperations::default(),
            instance_subscriptions: instances::InstanceBindings::default(),
            java,
            modpack,
            download_debug,
            content_debug: cx.new(|cx| ContentDebug::new(window, cx)),
            content_index,
            download_sources,
            inspection: instances::launch::Inspection::default(),
            memory_edits: memory_edits::MemoryEdits::default(),
            installations: HashMap::new(),
            launches: HashMap::new(),
            environment_feedback: environment::EnvironmentFeedback::default(),
            language_picker: Self::new_language_picker(window, cx),
            activity: activity::ActivityLog::new(),
            account_events: PanelSubscriptions::default(),
            install_watchers: HashMap::new(),
            launch_watchers: HashMap::new(),
        };

        view.initialize_events(cx);
        view.observe_instance_window(window, cx);
        view
    }

    fn initialize_events(&mut self, cx: &mut Context<'_, Self>) {
        let player_input = self.player_input.clone();
        cx.subscribe(&player_input, Self::player_changed).detach();
        self.bind_account_events(cx);
        self.bind_instance_events(cx);
        self.record_loaded_selection(None);
        self.record_data_root();
    }

    fn debug_page_is_open(&self) -> bool {
        self.page == shell::Page::Debug
    }

    fn new_accounts(
        loaded: &Loaded,
        player_input: Entity<InputState>,
        events: DesktopEvents,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<accounts::AccountsPanel> {
        let accounts = cx.new(|cx| {
            accounts::AccountsPanel::new(
                loaded.paths.as_ref(),
                player_input,
                loaded.settings.as_ref(),
                events,
                window,
                cx,
            )
        });
        cx.observe(&accounts, |_, _, cx| cx.notify()).detach();
        accounts
    }

    fn new_profile_creation(
        loaded: &Loaded,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<profile_creation::ProfileCreation> {
        let options = DownloadOptions::from_settings(loaded.settings.as_ref());
        let form = cx.new(|cx| {
            profile_creation::ProfileCreation::new(loaded.paths.is_some(), options, window, cx)
        });
        form.update(cx, |form, cx| {
            form.configure_roots(loaded.settings.as_ref(), window, cx)
        });
        cx.subscribe(&form, Self::create_profile).detach();
        form
    }

    fn new_modpack_import(
        loaded: &Loaded,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<ModpackImport> {
        let modpack = cx.new(|cx| ModpackImport::new(window, cx));
        modpack.update(cx, |view, cx| {
            view.set_enabled(loaded.paths.is_some(), cx);
            view.configure_roots(loaded.settings.as_ref(), window, cx);
        });
        cx.subscribe_in(&modpack, window, Self::modpack_event)
            .detach();
        cx.observe(&modpack, Self::modpack_download_changed)
            .detach();
        modpack
    }

    fn new_download_debug(
        paths: Option<DataDir>,
        settings: Option<&SettingsData>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<download_debug::DownloadDebug> {
        let options = DownloadOptions::from_settings(settings);
        cx.new(|cx| download_debug::DownloadDebug::new(paths, options, window, cx))
    }

    fn modpack_download_changed(&mut self, _: Entity<ModpackImport>, cx: &mut Context<'_, Self>) {
        self.update_download_activity(cx);
        cx.notify();
    }

    fn update_download_activity(&self, cx: &mut Context<'_, Self>) {
        let active = self.modpack.read(cx).install_progress().is_some()
            || self
                .installations
                .values()
                .flat_map(|versions| versions.values())
                .any(|state| matches!(state, Installation::Running(_)));
        self.download_debug
            .update(cx, |debug, cx| debug.set_external_activity(active, cx));
    }

    fn new_java_panel(
        paths: Option<DataDir>,
        events: DesktopEvents,
        cx: &mut Context<'_, Self>,
    ) -> Entity<java::JavaPanel> {
        let panel = cx.new(|cx| java::JavaPanel::new(paths, events, cx));
        cx.subscribe(&panel, Self::java_changed).detach();
        cx.observe(&panel, |_, _, cx| cx.notify()).detach();
        panel
    }

    fn java_changed(
        &mut self,
        _: Entity<java::JavaPanel>,
        event: &java::JavaEvent,
        cx: &mut Context<'_, Self>,
    ) {
        match event {
            java::JavaEvent::RefreshStarted => self.inspection.mark_java_refresh(),
            java::JavaEvent::CatalogChanged => self.inspection.invalidate_refreshed_catalog(),
            java::JavaEvent::CatalogWritten => self.invalidate_inspection(),
        }
        cx.notify();
    }

    fn player_changed(
        &mut self,
        _: Entity<InputState>,
        event: &InputEvent,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(event, InputEvent::Change) {
            self.invalidate_inspection();
            cx.notify();
        }
    }

    fn player_name(&self, cx: &Context<'_, Self>) -> String {
        self.accounts.read(cx).player_name(cx)
    }

    fn preview_session(&self, cx: &Context<'_, Self>) -> Session {
        self.accounts.read(cx).preview_session(cx)
    }

    fn account_selection_pending(&self, cx: &Context<'_, Self>) -> bool {
        self.accounts.read(cx).account_selection_pending()
    }

    /// Drops the diagnostics preview, because what it described has changed.
    fn invalidate_inspection(&mut self) {
        self.inspection = instances::launch::Inspection::default();
    }

    /// The profile the creation form describes, once its marker is on disk.
    fn create_profile(
        &mut self,
        _: Entity<profile_creation::ProfileCreation>,
        request: &profile_creation::ProfileRequested,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(root) = &request.root {
            self.install_new_minecraft(root.clone(), request.name.clone(), &request.game, cx);
            return;
        }
        let Some(instances) = self.desktop_instances() else {
            return;
        };
        let name = request.name.clone();
        let game = request.game.clone();
        let input = name.clone();
        let task = cx.background_spawn(async move {
            instances
                .create(&input, game)
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |view, cx| view.show_creation(&name, result, cx));
        })
        .detach();
    }

    fn show_creation(
        &mut self,
        name: &str,
        result: Result<PathBuf, String>,
        cx: &mut Context<'_, Self>,
    ) {
        match result {
            Ok(directory) => self
                .activity
                .success(format!("Created {name} at {}", directory.display())),
            Err(error) => self.activity.error(error),
        }
        cx.notify();
    }

    fn set_settings(&mut self, settings: Option<SettingsData>, cx: &mut Context<'_, Self>) {
        let options = DownloadOptions::from_settings(settings.as_ref());
        self.profile_creation.update(cx, |form, cx| {
            form.configure(self.paths.is_some(), options.clone(), cx)
        });
        self.download_debug.update(cx, |debug, cx| {
            debug.configure(self.paths.clone(), options, cx)
        });
        self.accounts.update(cx, |accounts, _| {
            accounts.configure_sign_in(settings.as_ref())
        });
        self.settings = settings;
    }

    pub(super) fn reload(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        self.memory_edits.invalidate();
        let loaded = load_at(paths);
        self.apply_loaded(loaded, window, cx);
        self.activity.info("Reloaded settings and instances");
        cx.notify();
    }

    fn apply_loaded(&mut self, loaded: Loaded, window: &mut Window, cx: &mut Context<'_, Self>) {
        let previous = self.paths.as_ref();
        let current = loaded.paths.as_ref();
        let same_data = previous.map(|paths| paths.path(DataPath::Root))
            == current.map(|paths| paths.path(DataPath::Root));
        let same_instances = previous.map(|paths| paths.path(DataPath::Profiles))
            == current.map(|paths| paths.path(DataPath::Profiles));
        let previous_selection = (same_instances || same_data)
            .then(|| self.selected_instance_id())
            .flatten();
        self.paths = loaded.paths;
        self.discover
            .update(cx, |view, cx| view.set_paths(self.paths.clone(), cx));
        if !same_data {
            self.bind_account_events(cx);
        }
        self.modpack
            .update(cx, |view, cx| view.set_enabled(self.paths.is_some(), cx));
        let language = loaded
            .settings
            .as_ref()
            .map(|settings| settings.launcher_language())
            .unwrap_or_default();
        self.set_settings(loaded.settings, cx);
        self.configure_instance_destinations(window, cx);
        self.bind_instance_events(cx);
        self.apply_launcher_language(language, window, cx);
        self.accounts.update(cx, |accounts, cx| {
            accounts.reload(self.paths.as_ref(), same_data, window, cx)
        });
        self.origin = loaded.origin;
        self.reload_sources(window, cx);
        self.notice = loaded.notice;
        self.theme = self
            .settings
            .as_ref()
            .map(|settings| settings.theme())
            .unwrap_or_default();
        self.environment_feedback.clear();
        self.java
            .update(cx, |panel, cx| panel.reload(self.paths.clone(), cx));
        let game_language = self
            .settings
            .as_ref()
            .map(|settings| settings.default_game_language().to_owned())
            .unwrap_or_default();
        self.game_language.set_value(game_language, window, cx);
        // Load only after binding the subscription so commits on the new root
        // appear in this snapshot or in a subsequent notification.
        let instances = crate::scan_instances(self.paths.as_ref(), self.settings.as_ref());
        self.instances
            .replace(instances, same_instances || same_data);
        if self.page == shell::Page::Debug {
            self.sync_content_index(window, cx);
        }
        self.record_loaded_selection(previous_selection);
        self.invalidate_inspection();

        let root_text = Self::data_root_text(self.paths.as_ref());
        self.root_input
            .update(cx, |state, cx| state.set_value(root_text, window, cx));
        self.refresh_workspace_input(window, cx);
        palette_for(self.theme).apply(cx);
    }

    fn configure_instance_destinations(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.modpack.update(cx, |view, cx| {
            view.configure_roots(self.settings.as_ref(), window, cx)
        });
        self.profile_creation.update(cx, |form, cx| {
            form.configure_roots(self.settings.as_ref(), window, cx)
        });
    }

    fn modpack_event(
        &mut self,
        view: &Entity<ModpackImport>,
        event: &ImportEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let ImportEvent::InstallRequested = event;
        self.install_modpack(view, window, cx);
    }

    fn install_modpack(
        &mut self,
        view: &Entity<ModpackImport>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let options = axlauncher_core::desktop::sources::DownloadOptions::from_settings(
            self.settings.as_ref(),
        );
        let events = self.events.clone();
        view.update(cx, |view, cx| {
            view.install(paths, options, events, window, cx)
        });
    }

    fn record_loaded_selection(
        &mut self,
        previous: Option<axlauncher_core::desktop::instance_model::InstanceId>,
    ) {
        if let Err(error) = self.publish_instance_selection(previous, EventOrigin::System) {
            self.activity.error(error.to_string());
        }
    }

    fn record_data_root(&mut self) {
        match &self.paths {
            Some(paths) => self.activity.info(format!(
                "Data root: {}",
                paths.path(DataPath::Root).display()
            )),
            None => self.activity.error("Data root unknown"),
        }
    }

    fn settings_readonly(&self) -> bool {
        self.settings.is_none()
            || self.paths.is_none()
            || matches!(
                self.origin,
                Some(SettingsOrigin::ReadOnlyOtherSchema { .. })
            )
    }

    fn fallen_proxy(&self) -> Option<ServiceHost> {
        fallen_proxy(self.settings.as_ref())
    }
}

fn settings_appearance(settings: Option<&SettingsData>) -> (ThemeChoice, &str) {
    settings.map_or((ThemeChoice::default(), ""), |settings| {
        (settings.theme(), settings.default_game_language())
    })
}
