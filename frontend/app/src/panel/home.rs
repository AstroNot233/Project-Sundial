// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The Home page's current instance block and launch dock.

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, Context, DesignIcon, Disableable, IntoElement, home_dock, home_stat, home_stats,
    home_version_block, play_button, v_flex,
};

use crate::i18n::tr;

use super::RootView;

impl RootView {
    /// Shows the selected instance and a dock that launches it.
    pub(super) fn render_home(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let Some(instance) = self.instances.selected() else {
            return v_flex().into_any_element();
        };
        let directory = instance.location().directory().to_path_buf();
        let (version, loader) = game_labels(instance, cx);
        let stats = home_stats([home_stat(loader, "", tr(cx, "home.loader"), cx)], cx);
        let play = play_button("home-play", self.account_selection_pending(cx), cx)
            .label(tr(cx, "home.play"))
            .disabled(instance.game().and_then(|game| game.version()).is_none())
            .on_click(cx.listener(move |view, _, _, cx| view.launch(&directory, cx)));
        v_flex()
            .gap_6()
            .child(home_version_block(
                DesignIcon::Box,
                instance.name().to_owned(),
                tr(cx, "home.current-instance"),
                version,
                cx,
            ))
            .child(home_dock(cx).child(stats).child(play))
            .into_any_element()
    }
}

/// The base game version and loader name shown on Home.
fn game_labels(
    instance: &axlauncher_core::desktop::instance_model::Instance,
    cx: &axlauncher_ui::App,
) -> (String, String) {
    let Some(game) = instance.game() else {
        return (
            tr(cx, "instances.no-version").to_owned(),
            "Vanilla".to_owned(),
        );
    };
    let version = game
        .base()
        .unwrap_or_else(|| tr(cx, "instances.no-version"))
        .to_owned();
    let loader = game
        .loader()
        .map_or_else(|| "Vanilla".to_owned(), |loader| loader.kind().to_string());
    (version, loader)
}
