// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_spi::{GameObserver, GameSignal};
use std::{
    fs::File,
    sync::{Arc, Mutex, OnceLock},
    time::Instant,
};

/// The game-tree lock ends at spawn while the workspace lock follows the run.
pub(super) fn observer(
    game: File,
    notice: impl Fn(Option<GameSignal>) + Send + Sync + 'static,
) -> (Arc<dyn GameObserver>, Arc<OnceLock<Instant>>) {
    let started = Arc::new(OnceLock::new());
    (
        Arc::new(CoreObserver {
            game: Mutex::new(Some(game)),
            started: Arc::clone(&started),
            notice,
        }),
        started,
    )
}

struct CoreObserver<F> {
    game: Mutex<Option<File>>,
    started: Arc<OnceLock<Instant>>,
    notice: F,
}
impl<F: Fn(Option<GameSignal>) + Send + Sync> GameObserver for CoreObserver<F> {
    fn spawned(&self, _pid: u32) {
        drop(
            self.game
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take(),
        );
        self.started.get_or_init(Instant::now);
        (self.notice)(None);
    }
    fn signal(&self, signal: GameSignal) {
        (self.notice)(Some(signal));
    }
}
