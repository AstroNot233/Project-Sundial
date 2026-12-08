// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use axlauncher_event::{EventBus, EventEnvelope, EventOrigin};
use axlauncher_storage::{DataDir, workspace_games_running};
use tokio::{sync::mpsc, task::spawn_blocking, time::sleep};
use tokio_util::sync::CancellationToken;

use crate::desktop::{
    content::{
        ContentInstance, ContentMaintenanceCompleted, RefreshMode, RemoteCoverage, adapters, round,
        runtime,
    },
    data::lock_active_workspace,
};

use super::{ContentTasks, State, lock_state};

const BATCH_INTERVAL: Duration = Duration::from_secs(60);
const GAME_CHECK_INTERVAL: Duration = Duration::from_secs(2);
const HASHES_PER_BATCH: usize = 16;

type Queue = VecDeque<(ContentInstance, usize)>;
type Discover = fn(&DataDir) -> Vec<ContentInstance>;

impl ContentTasks {
    pub(in crate::desktop) fn start_maintenance(
        self: &Arc<Self>,
        bus: EventBus,
        data: DataDir,
        discover: Discover,
    ) {
        if let Some(runtime) = runtime() {
            drop(runtime.spawn(Arc::clone(self).maintain(bus, data, discover)));
        }
    }

    async fn maintain(self: Arc<Self>, bus: EventBus, data: DataDir, discover: Discover) {
        let mut queue = Queue::new();
        let mut delay = BATCH_INTERVAL;
        loop {
            tokio::select! {
                biased;
                () = self.shutdown.cancelled() => break,
                () = sleep(delay) => (),
            }
            let retry = self
                .run_maintenance(&bus, &data, discover, &mut queue)
                .await;
            delay = retry.unwrap_or(BATCH_INTERVAL);
        }
    }

    async fn run_maintenance(
        &self,
        bus: &EventBus,
        data: &DataDir,
        discover: Discover,
        queue: &mut Queue,
    ) -> Option<Duration> {
        let stop = self.begin_maintenance()?;
        let result = maintain_batch(data, discover, queue, &stop).await;
        let interrupted = stop.is_cancelled();
        stop.cancel();
        lock_state(&self.state).maintenance = None;
        let (directory, coverage) = result?;
        if !interrupted && !self.shutdown.is_cancelled() {
            self.publish_maintenance(bus, &directory);
        }
        match coverage {
            RemoteCoverage::RateLimited {
                retry_after_seconds,
            } => Some(BATCH_INTERVAL.max(Duration::from_secs(retry_after_seconds.into()))),
            _ => None,
        }
    }

    fn publish_maintenance(&self, bus: &EventBus, directory: &Path) {
        let event = EventEnvelope::new(
            self.scope(directory),
            EventOrigin::System,
            ContentMaintenanceCompleted(self.next_revision()),
        );
        if let Err(error) = bus.try_publish(event) {
            tracing::trace!(%error, "could not notify the instance of refreshed content metadata");
        }
    }

    fn begin_maintenance(&self) -> Option<CancellationToken> {
        let mut state = lock_state(&self.state);
        if state.closed
            || state.maintenance.is_some()
            || !state.refreshes.is_empty()
            || !state.projects.is_empty()
            || !state.directories.is_empty()
        {
            return None;
        }
        let stop = self.shutdown.child_token();
        state.maintenance = Some(stop.clone());
        Some(stop)
    }
}

impl State {
    pub(super) fn interrupt_maintenance(&self) {
        if let Some(stop) = self.maintenance.as_ref() {
            stop.cancel();
        }
    }
}

async fn maintain_batch(
    data: &DataDir,
    discover: Discover,
    queue: &mut Queue,
    stop: &CancellationToken,
) -> Option<(PathBuf, RemoteCoverage)> {
    if !games_idle(data).await || stop.is_cancelled() {
        return None;
    }
    if queue.is_empty() {
        let data = data.clone();
        *queue = spawn_blocking(move || maintenance_queue(&data, discover))
            .await
            .ok()?;
    }
    let (instance, offset) = queue.pop_front()?;
    let (target, hashes, more) = {
        let (data, instance) = (data.clone(), instance.clone());
        spawn_blocking(move || {
            let _workspace = lock_active_workspace(&data).ok()?;
            instance.belongs_to(&data).then_some(())?;
            round::cached_hashes(&instance, offset, HASHES_PER_BATCH).ok()
        })
        .await
        .ok()??
    };
    if hashes.is_empty() {
        if more {
            queue.push_back((instance, offset.saturating_add(HASHES_PER_BATCH)));
        }
        return None;
    }
    if !games_idle(data).await || stop.is_cancelled() {
        queue.push_front((instance, offset));
        return None;
    }
    let (send, receive) = mpsc::unbounded_channel();
    for hash in hashes {
        send.send(hash).ok()?;
    }
    drop(send);
    let (progress, _updates) = mpsc::unbounded_channel();
    let reply = adapters::start_desktop(
        data.clone(),
        receive,
        progress,
        RefreshMode::Normal,
        target,
        stop.clone(),
        true,
    );
    let result = wait_for_catalog(data, stop, reply)
        .await
        .map(|coverage| (instance.directory().to_owned(), coverage));
    if result.is_none() {
        queue.push_front((instance, offset));
    } else if more {
        queue.push_back((instance, offset.saturating_add(HASHES_PER_BATCH)));
    }
    result
}

fn maintenance_queue(data: &DataDir, discover: Discover) -> Queue {
    let Ok(_workspace) = lock_active_workspace(data) else {
        return Queue::new();
    };
    discover(data)
        .into_iter()
        .filter(|instance| instance.cache_path().is_file())
        .map(|instance| (instance, 0))
        .collect()
}

async fn wait_for_catalog(
    data: &DataDir,
    stop: &CancellationToken,
    mut reply: tokio::sync::oneshot::Receiver<RemoteCoverage>,
) -> Option<RemoteCoverage> {
    loop {
        tokio::select! {
            biased;
            () = stop.cancelled() => return None,
            result = &mut reply => return Some(result.unwrap_or(RemoteCoverage::Offline)),
            () = sleep(GAME_CHECK_INTERVAL) => {
                if !games_idle(data).await {
                    stop.cancel();
                    return None;
                }
            }
        }
    }
}

async fn games_idle(data: &DataDir) -> bool {
    let data = data.clone();
    matches!(
        spawn_blocking(move || workspace_games_running(&data)).await,
        Ok(Ok(false))
    )
}

#[cfg(test)]
#[path = "../../../../../../../tests/backend/core/src/desktop/events/content/tasks/maintenance.rs"]
mod tests;
