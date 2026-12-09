// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The desktop workspace and state shared across its pages.

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::path::PathBuf;

#[cfg(feature = "dev-tools")]
use axlauncher_core::desktop::accounts::PreviewSession;
use axlauncher_core::desktop::accounts::SignInProxy;
use axlauncher_core::desktop::bootstrap::DataRoot;
use axlauncher_core::desktop::content::ContentClient;
use axlauncher_core::desktop::events::{DesktopEvents, EventOrigin, EventScope};
use axlauncher_core::desktop::instance_model::{Instance, InstanceId};
use axlauncher_core::desktop::settings::{
    SettingsClient, SettingsCommandError, SettingsReply, SettingsSnapshot, ThemeChoice,
    fallen_proxy,
};
use axlauncher_scheduler::{FrontendScheduler, UiKey};
#[cfg(feature = "dev-tools")]
use axlauncher_ui::InputEvent;
use axlauncher_ui::{AppContext, Context, Entity, InputState, Task, Window};

use crate::Loaded;
use crate::discover::Discover;
use crate::event_subscriptions::PanelSubscriptions;
use crate::installations::Installation;
use crate::launches::Launch;
use crate::modpacks::attempts::ModpackAttempts;
use crate::ui_scheduler::{submit_window_reply, ui_scheduler};

pub(crate) mod accounts;
mod activity;
#[cfg(feature = "dev-tools")]
mod component_preview;
mod construction;
#[cfg(feature = "dev-tools")]
#[path = "dev_tools/content_debug.rs"]
mod content_debug;
mod discover_modpacks;
#[cfg(feature = "dev-tools")]
#[path = "dev_tools/download_debug.rs"]
mod download_debug;
#[path = "panel/downloads/limits.rs"]
mod download_limits;
#[path = "panel/downloads/page.rs"]
mod downloads;
mod environment;
mod home;
mod instances;
mod java;
mod memory_edits;
mod profile_creation;
mod service_sources;
mod shell;

const DEFAULT_PLAYER: &str = "Player";

pub(crate) struct RootView {
    page: shell::Page,
    events: DesktopEvents,
    ui: FrontendScheduler,
    paths: Option<DataRoot>,
    notice: Option<String>,
    operation_feedback: Option<Result<String, String>>,
    library_view: instances::LibraryView,
    settings: Option<SettingsSnapshot>,
    settings_client: Option<SettingsClient>,
    last_settings_commit: Option<(EventScope, NonZeroU64)>,
    theme: ThemeChoice,
    workspace_input: Entity<InputState>,
    root_editing: bool,
    player_input: Entity<InputState>,
    accounts: Entity<accounts::AccountsPanel>,
    profile_creation: Entity<profile_creation::ProfileCreation>,
    instances: instances::InstancesState,
    instance_operations: instances::InstanceOperations,
    instance_subscriptions: instances::InstanceBindings,
    java: Entity<java::JavaPanel>,
    modpack_attempts: Entity<ModpackAttempts>,
    pack_checks: HashMap<
        axlauncher_core::desktop::instance_model::InstanceId,
        discover_modpacks::CheckedPack,
    >,
    downloads: Entity<downloads::DownloadsPanel>,
    #[cfg(feature = "dev-tools")]
    download_debug: Entity<download_debug::DownloadDebug>,
    #[cfg(feature = "dev-tools")]
    content_debug: Entity<content_debug::ContentDebug>,
    #[cfg(feature = "dev-tools")]
    component_preview: Entity<component_preview::ComponentPreview>,
    content_index: Entity<instances::ContentIndexDebug>,
    content_client: ContentClient,
    discover: Entity<Discover>,
    download_limits: download_limits::DownloadLimits,
    download_sources: service_sources::DownloadSources,
    #[cfg(feature = "dev-tools")]
    inspection: instances::launch::Inspection,
    memory_edits: memory_edits::MemoryEdits,
    installations: HashMap<PathBuf, HashMap<String, Installation>>,
    launches: HashMap<PathBuf, (String, Launch)>,
    crash_reports: HashMap<PathBuf, EventScope>,
    game_language: environment::GameLanguageField,
    environment_feedback: environment::EnvironmentFeedback,
    language_picker: environment::LanguagePicker,
    activity: activity::ActivityLog,
    account_events: PanelSubscriptions,
    install_watchers: HashMap<PathBuf, Task<()>>,
    launch_controls: HashMap<PathBuf, axlauncher_core::desktop::launching::LaunchControl>,
    launch_watchers: HashMap<PathBuf, Task<()>>,
}

impl RootView {
    fn initialize_events(&mut self, cx: &mut Context<'_, Self>) {
        #[cfg(feature = "dev-tools")]
        cx.subscribe(&self.player_input, Self::player_changed)
            .detach();
        self.bind_account_events(cx);
        self.bind_instance_events(cx);
        self.record_loaded_selection(None);
        self.record_data_root();
    }

    fn instances_page_is_open(&self) -> bool {
        self.page == shell::Page::Instances
    }

    fn content_instance(&self) -> Option<axlauncher_core::desktop::instance_model::InstanceId> {
        match self.page {
            shell::Page::InstanceContent(id) => Some(id),
            _ => None,
        }
    }

    #[cfg(feature = "dev-tools")]
    fn debug_page_is_open(&self) -> bool {
        self.page == shell::Page::Debug
    }

    #[cfg(feature = "dev-tools")]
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

    #[cfg(feature = "dev-tools")]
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

    #[cfg(feature = "dev-tools")]
    fn preview_session(&self, cx: &Context<'_, Self>) -> PreviewSession {
        self.accounts.read(cx).preview_session(cx)
    }

    fn account_selection_pending(&self, cx: &Context<'_, Self>) -> bool {
        self.accounts.read(cx).account_selection_pending()
    }

    /// Drops the diagnostics preview, because what it described has changed.
    #[cfg(feature = "dev-tools")]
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
        let reply = instances.submit_create(name.clone(), request.game.clone());
        cx.spawn(async move |view, cx| {
            let result = reply.await.map_err(|error| error.to_string());
            view.update(cx, |view, cx| view.show_creation(&name, result, cx))
                .unwrap_or_else(report_creation_error);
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
            Ok(directory) => {
                self.show_operation_success(format!("Created {name} at {}", directory.display()))
            }
            Err(error) => self.show_operation_error(error),
        }
        cx.notify();
    }

    fn directory_snapshot_changed(
        &mut self,
        previous: Option<axlauncher_core::desktop::instance_model::InstanceId>,
        cx: &mut Context<'_, Self>,
    ) {
        self.record_loaded_selection(previous);
        #[cfg(feature = "dev-tools")]
        self.invalidate_inspection();
        self.defer_content_index(cx);
        self.sync_content_destinations(cx);
        cx.notify();
    }
    fn record_loaded_selection(
        &mut self,
        previous: Option<axlauncher_core::desktop::instance_model::InstanceId>,
    ) {
        if let Err(error) = self.publish_instance_selection(previous, EventOrigin::System) {
            self.show_operation_error(error.to_string());
        }
    }

    fn registered_pack_roots(&self) -> Vec<axlauncher_core::desktop::settings::MinecraftRoot> {
        self.settings
            .as_ref()
            .map(|settings| settings.minecraft_roots().cloned().collect::<Vec<_>>())
            .unwrap_or_default()
    }

    pub(super) fn pack_destinations(
        &self,
    ) -> (
        Vec<axlauncher_core::desktop::settings::MinecraftRoot>,
        crate::modpacks::install_folder::TakenFolders,
    ) {
        let roots = self.registered_pack_roots();
        let folders =
            std::iter::once(axlauncher_core::desktop::instance_model::InstanceRoot::Workspace)
                .chain(
                    roots
                        .iter()
                        .cloned()
                        .map(axlauncher_core::desktop::instance_model::InstanceRoot::Minecraft),
                )
                .map(|root| {
                    let folders = self
                        .instances
                        .entries()
                        .filter(|entry| entry.location().belongs_to(&root))
                        .filter_map(discover_modpacks::folder_name)
                        .collect::<std::collections::BTreeSet<_>>();
                    (root, folders)
                })
                .collect();
        (roots, folders)
    }

    pub(in crate::panel) fn prune_pack_checks(&mut self) {
        let instances = &self.instances;
        self.pack_checks.retain(|id, checked| {
            instances
                .entries()
                .any(|entry| entry.id() == *id && entry.pack_link() == Some(&checked.link))
        });
    }

    fn sync_modpack_context(&mut self, cx: &mut Context<'_, Self>) {
        self.prune_pack_checks();
        let linked = self
            .instances
            .entries()
            .filter_map(discover_modpacks::linked_pack)
            .collect();
        self.discover
            .update(cx, |view, cx| view.set_linked_packs(linked, cx));
    }

    fn content_instance_entry(&self, id: InstanceId) -> Option<&Instance> {
        self.instances
            .entries()
            .find(|instance| instance.id() == id)
    }

    fn show_instance_content(
        &mut self,
        id: InstanceId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.navigate(shell::Page::InstanceContent(id), window, cx);
    }

    fn show_operation_error(&mut self, message: impl Into<String>) {
        let message = message.into();
        #[cfg(feature = "dev-tools")]
        self.activity.error(message.clone());
        self.operation_feedback = Some(Err(message));
    }

    fn show_operation_success(&mut self, message: String) {
        #[cfg(feature = "dev-tools")]
        self.activity.success(message.clone());
        self.operation_feedback = Some(Ok(message));
    }

    fn settings_readonly(&self) -> bool {
        self.paths.is_none()
            || self
                .settings
                .as_ref()
                .is_none_or(SettingsSnapshot::is_read_only)
    }

    fn apply_settings_reply(
        &mut self,
        commit: Option<
            &axlauncher_core::desktop::events::EventView<
                axlauncher_core::desktop::settings::SettingsCommitted,
            >,
        >,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.apply_settings_commit(commit, window, cx);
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

    fn fallen_proxy(&self) -> Option<SignInProxy> {
        fallen_proxy(self.settings.as_ref())
    }
}

fn report_creation_error(error: impl std::fmt::Display) {
    tracing::debug!(%error, "Instance creation reply outlived the view");
}
