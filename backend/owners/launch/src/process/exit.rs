// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::markers::ConsoleFact;
use crate::artifacts::ArtifactReader;
use axlauncher_spi::game::{
    CrashKind, ExitStatusFacts, GameObserver, GameRun, GameSignal, GameTermination, StartupFailure,
};
use std::{
    path::Path,
    time::{Duration, Instant, SystemTime},
};

#[derive(Default)]
pub(super) struct ExitFacts {
    status: ExitStatusFacts,
    stop_requested: bool,
    ready: bool,
    loading_at: Option<Instant>,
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
const WINDOW_SETTLE: Duration = Duration::from_secs(5);

impl ExitFacts {
    pub(super) fn is_ready(&self) -> bool {
        self.ready
    }

    pub(super) fn observe(&mut self, fact: ConsoleFact, observer: &GameObserver) {
        match fact {
            ConsoleFact::Report(path) => {
                self.report = true;
                self.crash_report = Some(path);
            }
            ConsoleFact::Unsaved => self.unsaved = true,
            ConsoleFact::JvmInit => self.jvm_init = true,
            ConsoleFact::Native => self.native = true,
            ConsoleFact::Stopping => self.stopping = true,
            ConsoleFact::ReloadStarted => self.loading_at = None,
            ConsoleFact::LoadingResources => self.loading_at = Some(Instant::now()),
            ConsoleFact::Ready => self.mark_ready(observer),
        }
    }

    pub(super) fn observe_window(&mut self, visible_since: Instant, observer: &GameObserver) {
        // Require a quiet period after observed resource work as well as window visibility.
        if let Some(loading_at) = self.loading_at
            && visible_since.max(loading_at).elapsed() >= WINDOW_SETTLE
        {
            self.mark_ready(observer);
        }
    }

    fn mark_ready(&mut self, observer: &GameObserver) {
        if !self.ready {
            self.ready = true;
            observer(GameSignal::Ready);
        }
    }

    pub(super) fn request_stop(&mut self) {
        self.stop_requested = true;
    }

    pub(super) fn finish(
        &mut self,
        status: ExitStatusFacts,
        reader: Option<&ArtifactReader<'_>>,
        pid: u32,
        started: SystemTime,
        console_log: &Path,
    ) -> GameRun {
        self.status = status;
        let termination = classify(self);
        let artifacts = crate::artifacts::collect(
            reader,
            pid,
            started,
            termination,
            &mut self.console,
            self.crash_report.as_deref(),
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
