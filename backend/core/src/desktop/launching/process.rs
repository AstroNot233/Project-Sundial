// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_spi::game::{GameObserver, GameSignal};
use axlauncher_storage::GameAccess;
use std::{
    fs::File,
    sync::{Arc, Mutex, OnceLock},
    time::Instant,
};

use super::{JavaPreference, LaunchFailure, LaunchJob};

impl LaunchJob {
    pub(super) fn lock_version(&self) -> Result<Option<[File; 2]>, LaunchFailure> {
        if !matches!(self.preference, JavaPreference::Minecraft(_)) {
            return Ok(None);
        }
        let game = &self.request.game_root;
        axlauncher_minecraft_instances::check_writable_tree(game)
            .map_err(|error| LaunchFailure::Failed(error.to_string()))?;
        let lock = |access| game.lock(access).map_err(version_lock_error);
        Ok(Some([
            lock(GameAccess::PlayVersion(self.version_id()))?,
            lock(GameAccess::PlayContent(self.instance_directory()))?,
        ]))
    }

    pub(super) fn record_playtime(&self, started: &OnceLock<Instant>) {
        if matches!(self.preference, JavaPreference::Minecraft(_))
            && let Some(started) = started.get()
            && let Err(error) = axlauncher_minecraft_instances::record_playtime(
                &self.request.game_root,
                self.version_id(),
                started.elapsed(),
            )
        {
            tracing::warn!(%error, "could not record Minecraft playtime");
        }
    }
}

fn version_lock_error(error: axlauncher_storage::LockError) -> LaunchFailure {
    LaunchFailure::Failed(format!("Cannot reserve this Minecraft version: {error}"))
}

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
