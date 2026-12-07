// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs::File;
use std::io;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use axlauncher_launch::ProcessLauncher;
use axlauncher_spi::Launcher;
use axlauncher_storage::{DataDir, record_workspace_game};

fn record_game(data: &DataDir, workspace: Option<&File>, id: u32) -> io::Result<()> {
    if workspace.is_some() {
        record_workspace_game(data, id)?;
    }
    Ok(())
}

/// The game-tree lock ends at process startup and the workspace lock follows the child.
pub(super) fn reporting_launcher(
    data: DataDir,
    workspace: Option<File>,
    game: File,
    running: impl Fn() + Send + Sync + 'static,
) -> (impl Launcher + Send + Sync, Arc<OnceLock<Instant>>) {
    let game = Mutex::new(Some(game));
    let started = Arc::new(OnceLock::new());
    let process_started = Arc::clone(&started);
    let launcher = ProcessLauncher::reporting(move |id| {
        record_game(&data, workspace.as_ref(), id)?;
        drop(game.lock().expect("launch guard").take());
        process_started.get_or_init(Instant::now);
        running();
        Ok(())
    });
    (launcher, started)
}
