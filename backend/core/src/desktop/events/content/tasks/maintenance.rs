// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    collections::VecDeque,
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use axlauncher_content_index::Target;
use axlauncher_event::{EventBus, EventEnvelope, EventOrigin};
use axlauncher_instance_content::file_reads::LocalHash;
use axlauncher_storage::{DataDir, workspace_games_running};
use tokio::{sync::mpsc, task::spawn_blocking, time::sleep};
use tokio_util::sync::CancellationToken;

use crate::desktop::{
    content::{
        ContentError, ContentInstance, ContentMaintenanceCompleted, RefreshMode, RemoteCoverage,
        adapters, round, runtime,
    },
    data::lock_active_workspace,
};

use super::{ContentTasks, State, lock_state};

const BATCH_INTERVAL: Duration = Duration::from_secs(60);
const GAME_CHECK_INTERVAL: Duration = Duration::from_secs(2);
const HASHES_PER_BATCH: usize = 16;

type Queue = VecDeque<Position>;

struct Position {
    instance: ContentInstance,
    offset: usize,
    retried: bool,
}

impl Position {
    fn new(instance: ContentInstance) -> Self {
        Self {
            instance,
            offset: 0,
            retried: false,
        }
    }

    fn advance(self, more: bool, queue: &mut Queue) {
        if more {
            queue.push_back(Self {
                offset: self.offset.saturating_add(HASHES_PER_BATCH),
                retried: false,
                ..self
            });
        }
    }

    fn reschedule(self, result: Option<RemoteCoverage>, more: bool, queue: &mut Queue) {
        match result {
            None | Some(RemoteCoverage::RateLimited { .. }) => queue.push_front(self),
            Some(RemoteCoverage::TimedOut) if !self.retried => queue.push_front(Self {
                retried: true,
                ..self
            }),
            _ => self.advance(more, queue),
        }
    }

    async fn refresh(
        self,
        data: &DataDir,
        queue: &mut Queue,
        stop: &CancellationToken,
    ) -> Result<Option<(PathBuf, RemoteCoverage)>, ContentError> {
        let Some((target, hashes, more)) = self.cached_batch(data).await? else {
            return Ok(None);
        };
        if hashes.is_empty() {
            self.advance(more, queue);
            return Ok(None);
        }
        let directory = self.instance.directory().to_owned();
        let result = refresh_batch(data, target, hashes, stop).await?;
        self.reschedule(result, more, queue);
        Ok(result.map(|coverage| (directory, coverage)))
    }

    async fn cached_batch(
        &self,
        data: &DataDir,
    ) -> Result<Option<(Option<Target>, Vec<LocalHash>, bool)>, ContentError> {
        let (data, instance, offset) = (data.clone(), self.instance.clone(), self.offset);
        spawn_blocking(move || {
            let _workspace = lock_active_workspace(&data).map_err(io::Error::other)?;
            instance
                .belongs_to(&data)
                .then(|| round::cached_hashes(&instance, offset, HASHES_PER_BATCH))
                .transpose()
        })
        .await
        .map_err(io::Error::other)?
    }
}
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
        let (directory, coverage) = match result {
            Ok(result) => result?,
            Err(error) => {
                tracing::debug!(%error, "content maintenance batch deferred");
                return None;
            }
        };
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
) -> Result<Option<(PathBuf, RemoteCoverage)>, ContentError> {
    if stop.is_cancelled() || !games_idle(data).await? {
        return Ok(None);
    }
    if queue.is_empty() {
        let data = data.clone();
        *queue = spawn_blocking(move || maintenance_queue(&data, discover))
            .await
            .map_err(io::Error::other)??;
    }
    let Some(position) = queue.pop_front() else {
        return Ok(None);
    };
    position.refresh(data, queue, stop).await
}

async fn refresh_batch(
    data: &DataDir,
    target: Option<Target>,
    hashes: Vec<LocalHash>,
    stop: &CancellationToken,
) -> Result<Option<RemoteCoverage>, ContentError> {
    if stop.is_cancelled() || !games_idle(data).await? {
        return Ok(None);
    }
    let (send, receive) = mpsc::unbounded_channel();
    for hash in hashes {
        send.send(hash).map_err(|_| ContentError::Runtime)?;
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
    wait_for_catalog(data, stop, reply).await
}

fn maintenance_queue(data: &DataDir, discover: Discover) -> Result<Queue, ContentError> {
    let _workspace = lock_active_workspace(data).map_err(io::Error::other)?;
    Ok(discover(data)
        .into_iter()
        .filter_map(cached_position)
        .collect())
}

fn cached_position(instance: ContentInstance) -> Option<Position> {
    match instance.cache_path().symlink_metadata() {
        Ok(metadata) if metadata.is_file() => Some(Position::new(instance)),
        Ok(_) => None,
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => {
            tracing::debug!(%error, directory = %instance.directory().display(), "could not inspect the maintenance cache");
            None
        }
    }
}
async fn wait_for_catalog(
    data: &DataDir,
    stop: &CancellationToken,
    mut reply: tokio::sync::oneshot::Receiver<RemoteCoverage>,
) -> Result<Option<RemoteCoverage>, ContentError> {
    loop {
        tokio::select! {
            biased;
            () = stop.cancelled() => return Ok(None),
            result = &mut reply => return result.map(Some).map_err(|_| ContentError::Runtime),
            () = sleep(GAME_CHECK_INTERVAL) => {
                if !games_idle(data).await? {
                    stop.cancel();
                    return Ok(None);
                }
            }
        }
    }
}

async fn games_idle(data: &DataDir) -> Result<bool, ContentError> {
    let data = data.clone();
    let running = spawn_blocking(move || workspace_games_running(&data))
        .await
        .map_err(io::Error::other)??;
    Ok(!running)
}

#[cfg(test)]
#[path = "../../../../../../../tests/backend/core/src/desktop/events/content/tasks/maintenance.rs"]
mod tests;
