// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Constructs and connects the root view and its child panels.

use super::environment::RootInit;
use super::*;
use crate::Startup;

impl RootView {
    pub(crate) fn new(startup: Startup, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let Startup {
            palette: _,
            loaded,
            instances,
            events,
            settings,
            modpacks,
            content,
        } = startup;
        cx.set_global(super::instances::crash_dialog::LogShareRuntime(
            events.runtime(),
        ));
        let ui = ui_scheduler(cx);
        let workspace_input = Self::new_workspace_input(loaded.settings.as_ref(), window, cx);
        let player_input = cx.new(|cx| InputState::new(window, cx).placeholder(DEFAULT_PLAYER));
        let profile_creation = Self::new_profile_creation(&loaded, events.clone(), window, cx);
        let (theme, language) = environment::settings_appearance(loaded.settings.as_ref());
        let game_language = Self::new_game_language_field(language, window, cx);
        let modpack_attempts = cx.new(|_| ModpackAttempts::new(modpacks.clone()));
        let download_sources = Self::new_download_sources(loaded.settings.as_ref(), window, cx);
        let accounts =
            Self::new_accounts(&loaded, player_input.clone(), events.clone(), window, cx);
        let java = Self::new_java_panel(loaded.paths.clone(), events.clone(), cx);
        #[cfg(feature = "dev-tools")]
        let download_debug = Self::new_download_debug(&loaded, &events, window, cx);
        let content_index = Self::new_content_index(events.clone(), content.clone(), window, cx);
        let mut view = Self::assemble(
            RootInit {
                loaded,
                instances,
                events,
                ui,
                settings_client: settings,
                workspace_input,
                player_input,
                profile_creation,
                theme,
                game_language,
                modpacks,
                modpack_attempts,
                download_sources,
                accounts,
                java,
                #[cfg(feature = "dev-tools")]
                download_debug,
                content_index,
                content_client: content,
            },
            window,
            cx,
        );
        view.initialize_events(cx);
        view.sync_modpack_context(cx);
        view.observe_instance_window(window, cx);
        view
    }

    fn assemble(init: RootInit, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let loaded = init.loaded;
        #[cfg(feature = "dev-tools")]
        let component_preview = cx.new(|cx| component_preview::ComponentPreview::new(window, cx));
        Self {
            page: shell::Page::Home,
            lab: cx.new(|cx| axlauncher_lab::LabHome::new(window, cx)),
            downloads: Self::new_downloads(&init.events, window, cx),
            discover: Self::new_discover(&loaded, &init.events, &init.modpack_attempts, window, cx),
            #[cfg(feature = "dev-tools")]
            download_debug: init.download_debug,
            #[cfg(feature = "dev-tools")]
            content_debug: cx.new(|cx| content_debug::ContentDebug::new(window, cx)),
            #[cfg(feature = "dev-tools")]
            component_preview,
            content_index: init.content_index,
            content_client: init.content_client,
            events: init.events,
            ui: init.ui,
            game_language: init.game_language,
            download_limits: Self::new_download_limits(&loaded, window, cx),
            paths: loaded.paths,
            notice: loaded.notice,
            operation_feedback: None,
            library_view: super::instances::LibraryView::default(),
            settings: loaded.settings,
            settings_client: init.settings_client,
            last_settings_commit: None,
            theme: init.theme,
            workspace_input: init.workspace_input,
            root_editing: false,
            player_input: init.player_input,
            accounts: init.accounts,
            profile_creation: init.profile_creation,
            instances: instances::InstancesState::new(init.instances),
            instance_operations: instances::InstanceOperations::default(),
            instance_subscriptions: instances::InstanceBindings::default(),
            java: init.java,
            modpacks: init.modpacks,
            modpack_attempts: init.modpack_attempts,
            exports: HashMap::new(),
            pack_checks: std::collections::HashMap::new(),
            download_sources: init.download_sources,
            #[cfg(feature = "dev-tools")]
            inspection: instances::launch::Inspection::default(),
            memory_edits: memory_edits::MemoryEdits::default(),
            launches: HashMap::new(),
            crash_reports: HashMap::new(),
            environment_feedback: environment::EnvironmentFeedback::default(),
            language_picker: Self::new_language_picker(window, cx),
            activity: activity::ActivityLog::new(),
            account_events: PanelSubscriptions::default(),
            launch_controls: HashMap::new(),
            launch_watchers: HashMap::new(),
        }
    }

    fn new_discover(
        loaded: &Loaded,
        events: &DesktopEvents,
        attempts: &Entity<ModpackAttempts>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<Discover> {
        let discover = cx.new(|cx| Discover::new(loaded.paths.clone(), events.clone(), window, cx));
        cx.subscribe_in(&discover, window, Self::discover_pack_event)
            .detach();
        cx.subscribe_in(attempts, window, Self::discover_attempt_event)
            .detach();
        discover
    }

    fn new_download_limits(
        loaded: &Loaded,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> download_limits::DownloadLimits {
        download_limits::DownloadLimits::new(loaded.settings.as_ref(), window, cx)
    }

    fn new_downloads(
        events: &DesktopEvents,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<downloads::DownloadsPanel> {
        let panel = cx.new(|cx| downloads::DownloadsPanel::new(events, cx));
        cx.subscribe_in(&panel, window, Self::modpack_download_action)
            .detach();
        panel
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
        events: DesktopEvents,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<profile_creation::ProfileCreation> {
        let options = SettingsSnapshot::download_options(loaded.settings.as_ref());
        let form = cx.new(|cx| {
            profile_creation::ProfileCreation::new(
                loaded.paths.is_some(),
                options,
                events,
                window,
                cx,
            )
        });
        form.update(cx, |form, cx| {
            form.configure_roots(loaded.settings.as_ref(), window, cx)
        });
        cx.subscribe(&form, Self::create_profile).detach();
        cx.subscribe_in(&form, window, Self::browse_creation_directory)
            .detach();
        form
    }

    fn new_java_panel(
        paths: Option<DataRoot>,
        events: DesktopEvents,
        cx: &mut Context<'_, Self>,
    ) -> Entity<java::JavaPanel> {
        let panel = cx.new(|cx| java::JavaPanel::new(paths, events, cx));
        #[cfg(feature = "dev-tools")]
        cx.subscribe(&panel, Self::java_changed).detach();
        cx.observe(&panel, |_, _, cx| cx.notify()).detach();
        panel
    }
}
