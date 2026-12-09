// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_spi::{CrashKind, ExitStatusFacts, GameTermination, StartupFailure};

#[derive(Default)]
pub(super) struct ExitFacts {
    pub status: ExitStatusFacts,
    pub stop_requested: bool,
    pub ready: bool,
    pub jvm_init: bool,
    pub report: bool,
    pub unsaved: bool,
    pub native: bool,
    pub stopping: bool,
}

pub(super) fn classify(facts: &ExitFacts) -> GameTermination {
    use GameTermination::{Crashed, Exited, StartupFailed, Stopped};
    if facts.stop_requested {
        return Stopped;
    }
    if !facts.ready {
        if facts.jvm_init {
            return StartupFailed(StartupFailure::JvmInit);
        }
        if facts.report || facts.unsaved || facts.native {
            return StartupFailed(StartupFailure::CrashedDuringInit);
        }
        if facts.status.code == Some(0) && facts.stopping {
            return Exited;
        }
        return StartupFailed(StartupFailure::ExitedBeforeReady);
    }
    if facts.report || report_code(facts.status.code, -1) {
        return Crashed(CrashKind::Report);
    }
    if facts.unsaved || report_code(facts.status.code, -2) {
        return Crashed(CrashKind::ReportUnsaved);
    }
    if facts.native || native_status(facts.status) {
        return Crashed(CrashKind::Native);
    }
    if facts.status.code != Some(0) {
        return Crashed(CrashKind::AbnormalExit);
    }
    Exited
}

fn report_code(code: Option<i32>, expected: i32) -> bool {
    #[cfg(unix)]
    let expected = expected & 255;
    code == Some(expected)
}

fn native_status(status: ExitStatusFacts) -> bool {
    #[cfg(windows)]
    {
        status.code.is_some_and(|code| code as u32 >= 0xc000_0000)
    }
    #[cfg(unix)]
    {
        status.signal.is_some_and(|signal| {
            use rustix::process::Signal;
            [
                Signal::SEGV,
                Signal::ABORT,
                Signal::BUS,
                Signal::ILL,
                Signal::FPE,
            ]
            .iter()
            .any(|fatal| fatal.as_raw() == signal)
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/launch/src/process/exit.rs"]
mod tests;
