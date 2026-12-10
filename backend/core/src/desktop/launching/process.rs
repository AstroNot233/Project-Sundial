// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_spi::game::{GameObserver, GameSignal};
use std::{
    fs::File,
    sync::{Arc, Mutex, OnceLock},
    time::Instant,
};

/// The game-tree lock ends at spawn while the workspace lock follows the run.
pub(super) fn observer(
    game: File,
    notice: impl Fn(Option<GameSignal>) + Send + Sync + 'static,
) -> (Arc<GameObserver>, Arc<OnceLock<Instant>>) {
    let started = Arc::new(OnceLock::new());
    let game = Mutex::new(Some(game));
    let observed = Arc::clone(&started);
    let observer = move |signal| match signal {
        GameSignal::Spawned(_) => {
            drop(
                game.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take(),
            );
            observed.get_or_init(Instant::now);
            notice(None);
        }
        signal => notice(Some(signal)),
    };
    (Arc::new(observer), started)
}
