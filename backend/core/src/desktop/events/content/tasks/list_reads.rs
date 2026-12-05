// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axlauncher_storage::{DataDir, DataPath};
use tokio::{runtime::Runtime, sync::watch};

use super::ContentTasks;
use crate::desktop::content::{ContentError, ContentInstance, ContentList, listing::with_metadata};

type ReadResult = Result<ContentList, ContentError>;

#[derive(Default)]
pub(super) struct ListReads {
    active: Arc<Mutex<HashMap<PathBuf, ActiveRead>>>,
}

#[derive(Clone, PartialEq, Eq)]
struct ListSource {
    instance: ContentInstance,
    index: PathBuf,
    icons: PathBuf,
}

impl ListSource {
    fn new(instance: &ContentInstance, data: &DataDir) -> Self {
        Self {
            instance: instance.clone(),
            index: data.path(DataPath::ContentIndex).to_owned(),
            icons: data.path(DataPath::ContentIcons).to_owned(),
        }
    }
}

#[derive(Clone)]
struct ActiveRead {
    source: ListSource,
    revision: u64,
    result: watch::Receiver<Option<ReadResult>>,
}

impl ActiveRead {
    fn covers(&self, source: &ListSource, requested: u64) -> bool {
        self.source == *source && self.revision >= requested
    }

    async fn result(mut self) -> ReadResult {
        self.result
            .wait_for(Option::is_some)
            .await
            .map_err(|_| ContentError::Runtime)?
            .as_ref()
            .expect("published list result")
            .clone()
    }

    async fn settle_superseded(self) {
        if let Err(error) = self.result().await {
            tracing::debug!(%error, "superseded content list read failed");
        }
    }
}

impl ListReads {
    fn start(
        &self,
        runtime: &Runtime,
        source: &ListSource,
        revision: u64,
        read: impl FnOnce() -> ReadResult + Send + 'static,
    ) -> ActiveRead {
        let directory = source.instance.game_directory();
        let mut active = self.active.lock().expect("content list reads");
        if let Some(read) = active.get(directory) {
            return read.clone();
        }
        let (send, result) = watch::channel(None);
        let flight = ActiveRead {
            source: source.clone(),
            revision,
            result,
        };
        let directory = directory.to_owned();
        active.insert(directory.clone(), flight.clone());
        let active = Arc::clone(&self.active);
        let blocking = runtime.spawn_blocking(read);
        // Keep the read registered until blocking work exits, even if every caller leaves.
        runtime.spawn(async move {
            let result = blocking.await.unwrap_or(Err(ContentError::Runtime));
            active
                .lock()
                .expect("content list reads")
                .remove(&directory);
            send.send_replace(Some(result));
        });
        flight
    }
}

impl ContentTasks {
    pub(in crate::desktop::events::content) async fn read_list(
        self: &Arc<Self>,
        runtime: &Runtime,
        data: &DataDir,
        instance: &ContentInstance,
    ) -> ReadResult {
        let source = ListSource::new(instance, data);
        let requested = self.revision();
        let mut read = self.start_list(runtime, data, instance, &source);
        while !read.covers(&source, requested) {
            read.settle_superseded().await;
            read = self.start_list(runtime, data, instance, &source);
        }
        read.result().await
    }

    fn start_list(
        self: &Arc<Self>,
        runtime: &Runtime,
        data: &DataDir,
        instance: &ContentInstance,
        source: &ListSource,
    ) -> ActiveRead {
        let (tasks, data, instance) = (Arc::clone(self), data.clone(), instance.clone());
        self.reads.start(runtime, source, self.revision(), move || {
            tasks
                .list(&instance)
                .map(|list| with_metadata(list, &data, &instance))
        })
    }
}

#[cfg(test)]
#[path = "../../../../../../../tests/backend/core/src/desktop/events/content/tasks/list_reads.rs"]
mod tests;
