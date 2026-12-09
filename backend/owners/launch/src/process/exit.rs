// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::markers::ConsoleFact;
use axlauncher_spi::LaunchCommand;
use axlauncher_spi::{
    CrashKind, ExitStatusFacts, GameObserver, GameRun, GameSignal, GameTermination, StartupFailure,
};
use std::{path::Path, time::SystemTime};

#[derive(Default)]
pub(super) struct ExitFacts {
    status: ExitStatusFacts,
    stop_requested: bool,
    ready: bool,
    jvm_init: bool,
    report: bool,
    unsaved: bool,
    native: bool,
    stopping: bool,
    crash_report: Option<std::path::PathBuf>,
    console: std::collections::VecDeque<axlauncher_spi::game::ConsoleRecord>,
    console_bytes: usize,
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

const RING_LINES: usize = 4000;
const RING_BYTES: usize = 2 * 1024 * 1024;

impl ExitFacts {
    pub(super) fn is_ready(&self) -> bool {
        self.ready
    }

    pub(super) fn observe(&mut self, fact: ConsoleFact, observer: &dyn GameObserver) {
        match fact {
            ConsoleFact::Report(path) => {
                self.report = true;
                self.crash_report = Some(path);
            }
            ConsoleFact::Unsaved => self.unsaved = true,
            ConsoleFact::JvmInit => self.jvm_init = true,
            ConsoleFact::Native => self.native = true,
            ConsoleFact::Stopping => self.stopping = true,
            ConsoleFact::Ready => self.mark_ready(observer),
        }
    }

    pub(super) fn mark_ready(&mut self, observer: &dyn GameObserver) {
        if !self.ready {
            self.ready = true;
            observer.signal(GameSignal::Ready);
        }
    }

    pub(super) fn request_stop(&mut self) {
        self.stop_requested = true;
    }

    pub(super) fn finish(
        &mut self,
        status: ExitStatusFacts,
        stopped: bool,
        command: &LaunchCommand,
        pid: u32,
        started: SystemTime,
        console_log: &Path,
    ) -> GameRun {
        self.status = status;
        self.stop_requested |= stopped;
        let termination = classify(self);
        let artifacts = crate::artifacts::collect(
            command,
            pid,
            started,
            termination,
            &mut self.console,
            self.crash_report.as_deref(),
            console_log,
        );
        GameRun {
            termination,
            artifacts,
            exit: status,
            ready: self.ready,
            console_log: console_log.to_owned(),
        }
    }

    pub(super) fn record(&mut self, record: axlauncher_spi::game::ConsoleRecord) {
        self.console_bytes += record.text.len();
        self.console.push_back(record);
        while self.console.len() > RING_LINES || self.console_bytes > RING_BYTES {
            self.console_bytes -= self
                .console
                .pop_front()
                .map_or(0, |record| record.text.len());
        }
    }
}
