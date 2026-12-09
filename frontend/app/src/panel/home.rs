// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The Home page's current instance block and launch dock.

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, Context, DesignIcon, Disableable, Icon, IconName, IntoElement, div, home_account,
    home_dock, home_dock_actions, home_version_block, home_version_loader, play_button, v_flex,
};

use crate::i18n::tr;

use super::RootView;
use super::instances::{loader_kind, loader_label};

impl RootView {
    /// Shows the selected instance and a dock that launches it.
    pub(super) fn render_home(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let Some(instance) = self.instances.selected() else {
            return v_flex().into_any_element();
        };
        let directory = instance.location().directory().to_path_buf();
        let version = base_version(instance, cx);
        let kind = loader_kind(instance);
        let loader = home_version_loader(kind, loader_label(kind), cx);
        let play = play_button("home-play", self.account_selection_pending(cx), cx)
            .label(tr(cx, "home.play"))
            .disabled(instance.game().and_then(|game| game.version()).is_none())
            .on_click(cx.listener(move |view, _, window, cx| view.launch(&directory, window, cx)));
        v_flex()
            .gap_6()
            .child(
                home_version_block(
                    DesignIcon::Box,
                    instance.name().to_owned(),
                    tr(cx, "home.current-instance"),
                    version,
                    cx,
                )
                .child(loader),
            )
            .child(
                home_dock(cx).child(div()).child(
                    home_dock_actions()
                        .children(self.render_home_account(cx))
                        .child(play),
                ),
            )
            .into_any_element()
    }
}

impl RootView {
    fn render_home_account(&self, cx: &mut Context<'_, Self>) -> Option<impl IntoElement + use<>> {
        let accounts = self.accounts.read(cx);
        let account = accounts.selected()?;
        let provider = match account.server() {
            Some(server) => server.name().to_owned(),
            None if account.id().is_online() => tr(cx, "home.account-microsoft").to_owned(),
            None => tr(cx, "home.account-offline").to_owned(),
        };
        Some(home_account(
            Icon::new(IconName::User),
            account.name().to_owned(),
            provider,
            cx,
        ))
    }
}

/// The base game version shown as Home's large version.
fn base_version(
    instance: &axlauncher_core::desktop::instance_model::Instance,
    cx: &axlauncher_ui::App,
) -> String {
    instance
        .game()
        .and_then(|game| game.base().map(str::to_owned))
        .unwrap_or_else(|| tr(cx, "instances.no-version").to_owned())
}
