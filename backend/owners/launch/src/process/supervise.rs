// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{exit::ExitFacts, tree::Tree};
use axlauncher_game_window::{WindowProbe, is_loader_window, request_close, visible_windows};
use axlauncher_spi::{GameObserver, GameSignal, StopSignal};
use std::{
    io,
    process::Child,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const WINDOW_SETTLE: Duration = Duration::from_secs(5);
const SLOW_START: Duration = Duration::from_secs(180);
const GRACEFUL: Duration = Duration::from_secs(5);

pub(super) struct Supervisor {
    started: Instant,
    probe_at: Instant,
    window_since: Option<Instant>,
    window_shown: bool,
    slow_start: bool,
    stopping: Option<Instant>,
    forced: bool,
    warned: bool,
}

impl Supervisor {
    pub(super) fn new() -> Self {
        let started = Instant::now();
        Self {
            started,
            probe_at: started,
            window_since: None,
            window_shown: false,
            slow_start: false,
            stopping: None,
            forced: false,
            warned: false,
        }
    }

    pub(super) fn tick(
        &mut self,
        tree: &Tree,
        child: &mut Child,
        facts: &Arc<Mutex<ExitFacts>>,
        observer: &dyn GameObserver,
        stop: &StopSignal,
    ) -> io::Result<()> {
        let ready = facts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .ready;
        if stop.is_requested() {
            self.stop(tree, child, facts)?;
        }
        if !ready && !self.slow_start && self.started.elapsed() >= SLOW_START {
            self.slow_start = true;
            observer.signal(GameSignal::SlowStart);
        }
        if (!ready || !self.window_shown) && Instant::now() >= self.probe_at {
            self.probe_at = Instant::now() + Duration::from_secs(1);
            self.probe(tree, child, facts, observer);
        }
        Ok(())
    }

    fn probe(
        &mut self,
        tree: &Tree,
        child: &Child,
        facts: &Arc<Mutex<ExitFacts>>,
        observer: &dyn GameObserver,
    ) {
        let windows = tree
            .process_ids(child)
            .and_then(|pids| visible_windows(&pids));
        let Ok(WindowProbe::Windows(windows)) = windows else {
            return;
        };
        if !windows
            .iter()
            .any(|window| !window.title().is_some_and(is_loader_window))
        {
            self.window_since = None;
            return;
        }
        if !self.window_shown {
            self.window_shown = true;
            observer.signal(GameSignal::WindowShown);
        }
        if self.window_since.get_or_insert_with(Instant::now).elapsed() < WINDOW_SETTLE {
            return;
        }
        let mut facts = facts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if facts.ready {
            return;
        }
        facts.ready = true;
        observer.signal(GameSignal::Ready);
    }

    fn stop(
        &mut self,
        tree: &Tree,
        child: &mut Child,
        facts: &Arc<Mutex<ExitFacts>>,
    ) -> io::Result<()> {
        facts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .stop_requested = true;
        if self.stopping.is_none() {
            self.stopping = Some(Instant::now());
            close_game_windows(tree, child)?;
        }

        let elapsed = self
            .stopping
            .map(|started| started.elapsed())
            .unwrap_or_default();
        if elapsed >= GRACEFUL && !self.forced {
            tree.terminate(child)?;
            self.forced = true;
        }
        if elapsed >= GRACEFUL * 2 && !self.warned {
            self.warned = true;
            tracing::warn!("game remains alive after forced stop");
        }
        Ok(())
    }
}

fn close_game_windows(tree: &Tree, child: &Child) -> io::Result<()> {
    let windows = tree
        .process_ids(child)
        .and_then(|pids| visible_windows(&pids));
    let Ok(WindowProbe::Windows(windows)) = windows else {
        return tree.interrupt();
    };
    let mut closed = false;
    for window in windows {
        match request_close(&window) {
            Ok(()) => closed = true,
            Err(error) => tracing::debug!(%error, "could not request game window close"),
        }
    }
    if closed { Ok(()) } else { tree.interrupt() }
}
