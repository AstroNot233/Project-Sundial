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
        let ui = ui_scheduler(cx);
        let root_input = Self::new_root_input(loaded.paths.as_ref(), window, cx);
        let workspace_input = Self::new_workspace_input(loaded.settings.as_ref(), window, cx);
        let player_input = cx.new(|cx| InputState::new(window, cx).placeholder(DEFAULT_PLAYER));
        let profile_creation = Self::new_profile_creation(&loaded, events.clone(), window, cx);
        let (theme, language) = environment::settings_appearance(loaded.settings.as_ref());
        let game_language = Self::new_game_language_field(language, window, cx);
        let modpack = Self::new_modpack_import(modpacks, ui.clone(), &loaded, window, cx);
        let download_debug = Self::new_download_debug(
            loaded.paths.clone(),
            loaded.settings.as_ref(),
            events.download_center(),
            window,
            cx,
        );
        let content_index =
            Self::new_content_index(events.clone(), content, ui.clone(), window, cx);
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
            downloads: Self::new_downloads(&events, window, cx),
            discover: Self::new_discover(&loaded, &events, window, cx),
            events,
            ui,
            game_language,
            download_limits: Self::new_download_limits(&loaded, window, cx),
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

    fn new_discover(
        loaded: &Loaded,
        events: &DesktopEvents,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<Discover> {
        cx.new(|cx| Discover::new(loaded.paths.clone(), events.clone(), window, cx))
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
        form
    }

    fn new_java_panel(
        paths: Option<DataRoot>,
        events: DesktopEvents,
        cx: &mut Context<'_, Self>,
    ) -> Entity<java::JavaPanel> {
        let panel = cx.new(|cx| java::JavaPanel::new(paths, events, cx));
        cx.subscribe(&panel, Self::java_changed).detach();
        cx.observe(&panel, |_, _, cx| cx.notify()).detach();
        panel
    }
}
