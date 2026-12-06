// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{Bounds, WindowBounds, size};

#[test]
fn shell_options_keep_the_window_name_and_hand_the_bar_to_the_app() {
    let bounds = Bounds::new(crate::Point::default(), size(px(1200.), px(800.)));
    let options = shell_window_options(
        "Axolotl",
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            app_id: Some("axolotl".into()),
            ..Default::default()
        },
    );
    let titlebar = options.titlebar.expect("the shell configures a title bar");
    assert_eq!(
        titlebar.title.as_ref().map(|title| title.as_ref()),
        Some("Axolotl")
    );
    assert!(titlebar.appears_transparent);
    assert!(options.app_owns_titlebar_drag);
    assert_eq!(options.app_id.as_deref(), Some("axolotl"));
    assert_eq!(options.window_bounds, Some(WindowBounds::Windowed(bounds)));
    let linux = cfg!(target_os = "linux");
    assert_eq!(
        options.window_decorations,
        linux.then_some(crate::WindowDecorations::Client)
    );
}
