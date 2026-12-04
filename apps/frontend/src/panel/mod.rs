// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The desktop workspace and state shared across its pages.

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::path::PathBuf;

use axlauncher_core::desktop::events::DesktopEvents;
use axlauncher_core::desktop::settings::{
    SettingsClient, SettingsCommandError, SettingsReply, SettingsSnapshot, ThemeChoice,
    fallen_proxy,
};
use axlauncher_core::event::{EventOrigin, EventScope};
use axlauncher_core::launch::plan::Session;
use axlauncher_core::network_spi::ServiceHost;
use axlauncher_core::storage::DataDir;
use axlauncher_scheduler::{FrontendScheduler, UiKey};
use axlauncher_ui::{AppContext, Context, Entity, InputEvent, InputState, Task, Window};

use crate::Loaded;
use crate::content_debug::ContentDebug;
use crate::discover::Discover;
use crate::event_subscriptions::PanelSubscriptions;
use crate::installations::Installation;
use crate::launches::Launch;
use crate::modpacks::ModpackImport;
use crate::ui_scheduler::{submit_window_reply, ui_scheduler};

pub(crate) mod accounts;
mod activity;
mod construction;
#[path = "downloads/diagnostics.rs"]
mod download_debug;
#[path = "downloads/limits.rs"]
mod download_limits;
#[path = "downloads/page.rs"]
mod downloads;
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
    downloads: Entity<downloads::DownloadsPanel>,
    content_debug: Entity<ContentDebug>,
    content_index: Entity<instances::ContentIndexDebug>,
    discover: Entity<Discover>,
    download_limits: download_limits::DownloadLimits,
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
