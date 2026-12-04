// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The desktop workspace and state shared across its pages.

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::path::PathBuf;

use axlauncher_core::desktop::events::DesktopEvents;
use axlauncher_core::desktop::settings::{
    DownloadOptions, SettingsClient, SettingsCommandError, SettingsReply, SettingsSnapshot,
    ThemeChoice, fallen_proxy,
};
use axlauncher_core::event::{EventOrigin, EventScope};
use axlauncher_core::launch::plan::Session;
use axlauncher_core::network_spi::ServiceHost;
use axlauncher_core::storage::DataDir;
use axlauncher_scheduler::{FrontendScheduler, UiKey};
use axlauncher_ui::{AppContext, Context, Entity, InputEvent, InputState, Task, Window};

use crate::content_debug::ContentDebug;
use crate::discover::Discover;
use crate::event_subscriptions::PanelSubscriptions;
use crate::installations::Installation;
use crate::launches::Launch;
use crate::modpacks::ModpackImport;
use crate::ui_scheduler::{submit_window_reply, ui_scheduler};
use crate::{Loaded, Startup};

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

use environment::RootInit;

const DEFAULT_PLAYER: &str = "Player";

pub(crate) struct RootView {
    page: shell::Page,
    sidebar_collapsed: bool,
    events: DesktopEvents,
    ui: FrontendScheduler,
    paths: Option<DataDir>,
    notice: Option<String>,
    settings: Option<SettingsSnapshot>,
    settings_client: Option<SettingsClient>,
    last_settings_commit: Option<(EventScope, NonZeroU64)>,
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
            settings,
            modpacks,
        } = startup;
        let ui = ui_scheduler(cx);
        let root_input = Self::new_root_input(loaded.paths.as_ref(), window, cx);
        let workspace_input = Self::new_workspace_input(loaded.settings.as_ref(), window, cx);
        let player_input = cx.new(|cx| InputState::new(window, cx).placeholder(DEFAULT_PLAYER));
        let profile_creation = Self::new_profile_creation(&loaded, window, cx);
        let (theme, language) = environment::settings_appearance(loaded.settings.as_ref());
        let game_language = Self::new_game_language_field(language, window, cx);
        let modpack = Self::new_modpack_import(modpacks, ui.clone(), &loaded, window, cx);
        let download_debug =
            Self::new_download_debug(loaded.paths.clone(), loaded.settings.as_ref(), window, cx);
        let content_index = Self::new_content_index(events.clone(), window, cx);
        let download_sources = Self::new_download_sources(loaded.settings.as_ref(), window, cx);
        let accounts =
            Self::new_accounts(&loaded, player_input.clone(), events.clone(), window, cx);
        let java = Self::new_java_panel(loaded.paths.clone(), events.clone(), cx);
        let mut view = Self::assemble(
            RootInit {
                loaded,
                instances,
                events,
                ui,
                settings_client: settings,
                root_input,
                workspace_input,
                player_input,
                profile_creation,
                theme,
                game_language,
                modpack,
                download_debug,
                content_index,
                download_sources,
                accounts,
                java,
            },
            window,
            cx,
        );
        view.initialize_events(cx);
        view.observe_instance_window(window, cx);
        view
    }

    fn assemble(init: RootInit, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let RootInit {
            loaded,
            instances,
            events,
            ui,
            settings_client,
            root_input,
            workspace_input,
            player_input,
            profile_creation,
            theme,
            game_language,
            modpack,
            download_debug,
            content_index,
            download_sources,
            accounts,
            java,
        } = init;
        Self {
            page: shell::Page::Home,
            sidebar_collapsed: false,
            events,
            ui,
            discover: cx.new(|cx| Discover::new(loaded.paths.clone(), window, cx)),
            game_language,
            paths: loaded.paths,
            notice: loaded.notice,
            settings: loaded.settings,
            settings_client,
            last_settings_commit: None,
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
        }
    }

    fn initialize_events(&mut self, cx: &mut Context<'_, Self>) {
        let player_input = self.player_input.clone();
        cx.subscribe(&player_input, Self::player_changed).detach();
        self.bind_account_events(cx);
        self.bind_instance_events(cx);
        self.record_loaded_selection(None);
        self.record_data_root();
    }

    fn instances_page_is_open(&self) -> bool {
        self.page == shell::Page::Instances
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
        let options = DownloadOptions::from_snapshot(loaded.settings.as_ref());
        let form = cx.new(|cx| {
            profile_creation::ProfileCreation::new(loaded.paths.is_some(), options, window, cx)
        });
        form.update(cx, |form, cx| {
            form.configure_roots(loaded.settings.as_ref(), window, cx)
        });
        cx.subscribe(&form, Self::create_profile).detach();
        form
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

    pub(in crate::panel) fn check_instance_directories(&mut self, cx: &mut Context<'_, Self>) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        self.instances
            .begin_directory_check(|check| Self::run_directory_check(check, paths, cx));
    }

    fn run_directory_check(
        check: instances::DirectoryCheck,
        paths: DataDir,
        cx: &Context<'_, Self>,
    ) -> Task<()> {
        let work = cx.background_spawn(async move { check.run(&paths) });
        cx.spawn(async move |view, cx| {
            let updates = work.await;
            view.update(cx, |view, cx| view.finish_directory_check(updates, cx))
                .unwrap_or_else(
                    |error| tracing::debug!(%error, "Instance directory check outlived the view"),
                );
        })
    }

    fn finish_directory_check(
        &mut self,
        updates: Vec<instances::DirectoryUpdate>,
        cx: &mut Context<'_, Self>,
    ) {
        let previous = self.selected_instance_id();
        let (changed, pending) = self.instances.finish_directory_check(updates);
        if changed {
            self.record_loaded_selection(previous);
            self.invalidate_inspection();
            self.defer_content_index(cx);
            cx.notify();
        }
        if pending && self.instances_page_is_open() {
            self.check_instance_directories(cx);
        }
    }
    fn record_loaded_selection(
        &mut self,
        previous: Option<axlauncher_core::desktop::instance_model::InstanceId>,
    ) {
        if let Err(error) = self.publish_instance_selection(previous, EventOrigin::System) {
            self.activity.error(error.to_string());
        }
    }

    fn settings_readonly(&self) -> bool {
        self.paths.is_none()
            || self
                .settings
                .as_ref()
                .is_none_or(SettingsSnapshot::is_read_only)
    }

    fn submit_settings(
        &self,
        key: UiKey,
        reply: SettingsReply,
        apply: impl FnOnce(
            &mut Self,
            Result<(), SettingsCommandError>,
            &mut Window,
            &mut Context<'_, Self>,
        ) + 'static,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        submit_window_reply(
            &self.ui,
            key,
            reply,
            move |view, result, window, cx| {
                let feedback =
                    result.map(|commit| view.apply_settings_commit(commit.as_ref(), window, cx));
                apply(view, feedback, window, cx);
            },
            window,
            cx,
        );
    }

    fn fallen_proxy(&self) -> Option<ServiceHost> {
        fallen_proxy(self.settings.as_ref())
    }
}
