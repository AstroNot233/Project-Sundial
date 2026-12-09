// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{Launch, RowAction, launch_action};
use axlauncher_core::desktop::launching::CrashKind;

#[test]
fn failed_rows_can_launch_again() {
    let crashed = Launch::Crashed {
        kind: CrashKind::AbnormalExit,
        exit: None,
    };

    assert_eq!(launch_action(Some(&crashed)), RowAction::Launch);
}

#[test]
fn active_rows_keep_the_stop_action() {
    let running = Launch::Running;

    assert_eq!(launch_action(Some(&running)), RowAction::Stop);
}
