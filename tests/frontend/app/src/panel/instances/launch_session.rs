// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::{launching::LaunchEvent, settings::LauncherLanguage};

use super::{Launch, LaunchState, launch_status};

#[test]
fn launch_shows_starting_from_spawn_until_ready() {
    let mut event = LaunchEvent {
        state: LaunchState::Running,
        window_shown: true,
        slow_start: false,
    };

    for state in [
        LaunchState::Requested,
        LaunchState::Prepared,
        LaunchState::Starting,
        LaunchState::Running,
    ] {
        event.state = state;
        let status = launch_status(&event);
        assert!(matches!(status, Launch::Starting));
        assert_eq!(status.message(LauncherLanguage::English), "Starting");
        assert_eq!(
            status.message(LauncherLanguage::SimplifiedChinese),
            "正在启动"
        );
    }

    event.slow_start = true;
    assert!(matches!(
        launch_status(&event),
        Launch::SlowStart { window_shown: true }
    ));

    event.state = LaunchState::Ready;
    assert!(matches!(
        launch_status(&event),
        Launch::Ready { window_shown: true }
    ));

    event.state = LaunchState::Installing;
    let installing = launch_status(&event);
    assert!(installing.is_active());
    assert_eq!(
        installing.message(LauncherLanguage::English),
        "Installing game files…"
    );
}
