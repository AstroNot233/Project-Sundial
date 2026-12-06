// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    App, DesignIcon, IntoElement, h_flex, home_dock, home_stat, home_stats, home_version_block,
    play_button, v_flex,
};

use super::{preview_group, tr};

/// Shows the minimal Home's version block above its dock.
pub(super) fn render_home(cx: &App) -> impl IntoElement + use<> {
    let stats = home_stats(
        [
            home_stat(
                "3.6",
                tr(cx, "component-preview.hours"),
                tr(cx, "component-preview.play-time"),
                cx,
            ),
            home_stat(
                "2",
                tr(cx, "component-preview.hours-ago"),
                tr(cx, "component-preview.last-played"),
                cx,
            ),
        ],
        cx,
    );
    preview_group("component-preview.home", cx).child(
        v_flex()
            .gap_6()
            .child(home_version_block(
                DesignIcon::Box,
                tr(cx, "component-preview.instance-survival"),
                tr(cx, "component-preview.current-instance"),
                "1.21.6",
                cx,
            ))
            .child(home_dock(cx).child(stats).child(h_flex().gap_4().child(
                play_button("preview-home-play", false, cx).label(tr(cx, "component-preview.play")),
            ))),
    )
}
