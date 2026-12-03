// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The frontend's scheduler role instance over GPUI's foreground executor.

use axlauncher_scheduler::FrontendScheduler;
use axlauncher_ui::App;
use futures::task::SpawnError;

struct ForegroundSpawner(axlauncher_ui::ForegroundExecutor);

impl futures::task::LocalSpawn for ForegroundSpawner {
    fn spawn_local_obj(
        &self,
        future: futures::task::LocalFutureObj<'static, ()>,
    ) -> Result<(), SpawnError> {
        self.0.spawn(future).detach();
        Ok(())
    }
}

/// Builds the frontend role instance for this application.
pub(crate) fn ui_scheduler(cx: &App) -> FrontendScheduler {
    FrontendScheduler::new(ForegroundSpawner(cx.foreground_executor().clone()))
}
