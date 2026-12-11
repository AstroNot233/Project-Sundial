// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn stop_cancels_java_preparation_after_game_files_have_committed() {
    let launch = LaunchControl::default();
    let files = launch.begin_installation().unwrap();
    assert!(files.begin_commit());
    let java = launch.begin_installation().unwrap();
    assert!(java.is_pending());
    launch.stop();
    assert!(java.is_cancelled());
    assert!(files.is_saving());
    assert!(matches!(
        launch.begin_installation(),
        Err(LaunchFailure::Canceled)
    ));
}
