// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::terminal_title_key;
use axlauncher_core::desktop::launching::{CrashKind, GameTermination, StartupFailure};

#[test]
fn startup_failures_use_startup_titles() {
    assert_eq!(
        terminal_title_key(GameTermination::StartupFailed(StartupFailure::JvmInit)),
        "crash.startup.jvm-init"
    );
    assert_eq!(
        terminal_title_key(GameTermination::StartupFailed(
            StartupFailure::ExitedBeforeReady
        )),
        "crash.startup.exited-before-ready"
    );
}

#[test]
fn runtime_crashes_include_their_classification_in_the_title() {
    assert_eq!(
        terminal_title_key(GameTermination::Crashed(CrashKind::Native)),
        "crash.runtime.native"
    );
    assert_eq!(
        terminal_title_key(GameTermination::Crashed(CrashKind::AbnormalExit)),
        "crash.runtime.abnormal-exit"
    );
}
