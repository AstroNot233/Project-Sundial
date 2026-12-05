use axlauncher_core::desktop::events::EventView;
use axlauncher_core::desktop::{installation::InstallTerminal, modpacks::ModpackInstallTerminal};
use axlauncher_ui::Context;

use super::JavaPanel;

impl JavaPanel {
    pub(super) fn watch_installs(&mut self, cx: &mut Context<'_, Self>) {
        let events = self.events.clone();
        self.subscriptions.subscribe_latest(
            &events,
            "java-install-terminal",
            Self::install_finished::<InstallTerminal>,
            cx,
        );
        self.subscriptions.subscribe_latest(
            &events,
            "java-modpack-terminal",
            Self::install_finished::<ModpackInstallTerminal>,
            cx,
        );
    }

    fn install_finished<T>(&mut self, _: &EventView<T>, cx: &mut Context<'_, Self>) {
        self.refresh(cx);
    }
}
