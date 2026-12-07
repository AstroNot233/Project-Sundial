// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs::File;
use std::io;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use axlauncher_launch::{ProcessLauncher, flow, plan::Session};
use axlauncher_storage::{DataDir, GameAccess, record_workspace_game};

use super::{LaunchAttempt, LaunchFailure, launch_error, observe};

fn record_game(data: &DataDir, workspace: Option<&File>, id: u32) -> io::Result<()> {
    if workspace.is_some() {
        record_workspace_game(data, id)?;
    }
    Ok(())
}

impl LaunchAttempt {
    pub(super) async fn start_game(
        &mut self,
        session: &Session,
        workspace: Option<std::fs::File>,
    ) -> Result<(), LaunchFailure> {
        let lock = match self.job.request.game_root.lock(GameAccess::Launch) {
            Ok(lock) => lock,
            Err(error) => {
                return self
                    .fail(LaunchFailure::Failed(format!(
                        "Cannot lock shared game files for launch: {error}"
                    )))
                    .await;
            }
        };
        let _version = match self.job.lock_version() {
            Ok(version) => version,
            Err(failure) => return self.fail(failure).await,
        };
        if let Err(failure) = self.job.check_files() {
            return self.fail(failure).await;
        }
        let (java, request) = match self.job.configured_launch() {
            Ok(configured) => configured,
            Err(error) => return self.fail(launch_error(error)).await,
        };
        self.advance(observe::LaunchState::Prepared);
        if self.cancellation.is_cancelled() {
            self.finish_after_dispatch(observe::LaunchOutcome::Canceled, None)
                .await;
            return Err(LaunchFailure::Canceled);
        }
        self.advance(observe::LaunchState::Starting);

        // Keep installers out until the child has opened the prepared files,
        // but do not hold the launch lock for the whole play session.
        let running = self
            .observation
            .as_ref()
            .expect("live launch attempt")
            .running_notice();
        let lock = Mutex::new(Some(lock));
        let started = Arc::new(OnceLock::new());
        let process_started = Arc::clone(&started);
        let data = self.job.data.clone();
        let launcher = ProcessLauncher::reporting(move |id| {
            record_game(&data, workspace.as_ref(), id)?;
            drop(lock.lock().expect("launch guard").take());
            process_started.get_or_init(Instant::now);
            running();
            Ok(())
        });
        let result = flow::launch_with_session(&java, &launcher, request, session).await;
        self.job.record_playtime(&started);
        match result {
            Ok(_) => {
                self.finish_after_dispatch(observe::LaunchOutcome::Exited, None)
                    .await;
                Ok(())
            }
            Err(error) => self.fail(launch_error(error)).await,
        }
    }
}
