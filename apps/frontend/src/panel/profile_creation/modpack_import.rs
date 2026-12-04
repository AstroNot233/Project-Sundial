use axlauncher_core::desktop::{modpacks::ModpackClient, settings::SettingsSnapshot};
use axlauncher_scheduler::FrontendScheduler;
use axlauncher_ui::{AppContext, Context, Entity, Window};

use crate::Loaded;
use crate::modpacks::{ImportEvent, ModpackImport};
use crate::panel::RootView;

impl RootView {
    pub(in crate::panel) fn sync_modpack_root(&self, same_data: bool, cx: &mut Context<'_, Self>) {
        let enabled = self.paths.is_some();
        self.modpack
            .update(cx, |view, cx| view.set_root(enabled, same_data, cx));
    }

    pub(in crate::panel) fn new_modpack_import(
        client: ModpackClient,
        ui: FrontendScheduler,
        loaded: &Loaded,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<ModpackImport> {
        let modpack = cx.new(|cx| ModpackImport::new(client, ui, window, cx));
        modpack.update(cx, |view, cx| {
            view.set_enabled(loaded.paths.is_some(), cx);
            view.configure_roots(loaded.settings.as_ref(), window, cx);
        });
        cx.subscribe_in(&modpack, window, Self::modpack_event)
            .detach();
        modpack
    }

    pub(in crate::panel) fn modpack_download_action(
        &mut self,
        _: &Entity<crate::panel::downloads::DownloadsPanel>,
        action: &crate::panel::downloads::ManualAction,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        use crate::panel::downloads::ManualAction;
        let options = SettingsSnapshot::download_options(self.settings.as_ref());
        self.modpack.update(cx, |view, cx| match *action {
            ManualAction::Skip(id) => view.skip_manual_files(id, options, &self.events, window, cx),
            ManualAction::Abandon(id) => view.abandon_download(id, window, cx),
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
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let options = SettingsSnapshot::download_options(self.settings.as_ref());
        view.update(cx, |view, cx| {
            view.install(paths, options, &self.events, window, cx)
        });
    }
}
