use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use axlauncher_observability::{Metrics, metric};
use axlauncher_storage::{DataDir, DataPath};
use tracing::Instrument;

use crate::instance_settings::{Edit, Reply};
use crate::{Event, Image, Request, Service, WorkerKind};

type Worker = Arc<Service<Reply>>;
type ScopeKey = (PathBuf, PathBuf, PathBuf);
type ScopeSlots = HashMap<ScopeKey, Worker>;

static WORKERS: OnceLock<Workers> = OnceLock::new();

struct Workers {
    image: Image,
    executable: Result<PathBuf, String>,
    slots: Mutex<Option<ScopeSlots>>,
}

impl Workers {
    fn for_data(&self, data: &DataDir) -> Result<Worker, String> {
        let mut slots = self.slots.lock().expect("settings workers");
        let slots = slots.as_mut().ok_or("The settings worker is closed.")?;
        slots.retain(|_, worker| Arc::strong_count(worker) > 1 || !worker.is_reaped());
        let root = |path| Path::to_owned(data.path(path));
        let worker = slots
            .entry((
                data.identity().to_owned(),
                root(DataPath::Workspace),
                root(DataPath::Cache),
            ))
            .or_insert_with(|| {
                Arc::new(Service::new(
                    WorkerKind::InstanceSettings,
                    self.image,
                    self.executable.clone(),
                ))
            });
        Ok(Arc::clone(worker))
    }
}

pub(crate) fn configure(image: Image, executable: Result<PathBuf, String>) {
    let _ = WORKERS.set(Workers {
        image,
        executable,
        slots: Mutex::new(Some(HashMap::new())),
    });
}

pub(crate) fn take_workers() -> Vec<Worker> {
    let Some(workers) = WORKERS.get() else {
        return Vec::new();
    };
    workers
        .slots
        .lock()
        .expect("settings workers")
        .take()
        .unwrap_or_default()
        .into_values()
        .collect()
}

/// One edit is validated by a worker that never receives paths or documents.
pub async fn validate(data: &DataDir, edit: &Edit) -> Result<Reply, String> {
    let started = Instant::now();
    let metrics = Metrics::global();
    let span = tracing::info_span!("worker.settings.validate");
    let data = data.clone();
    let edit = edit.clone();
    let result = async {
        let request = tokio::task::spawn_blocking(move || {
            WORKERS
                .get()
                .ok_or("The embedded settings worker is unavailable.")?
                .for_data(&data)?
                .request(&data, edit)
        })
        .await
        .map_err(|error| error.to_string())??;
        receive_validation(request).await
    }
    .instrument(span)
    .await;
    metrics
        .histogram(metric::WORKER_REQUEST_DURATION)
        .observe(started.elapsed());
    result
}

async fn receive_validation(mut request: Request<Reply>) -> Result<Reply, String> {
    let mut validated = None;
    loop {
        if let Some(result) = validation_result(&mut validated, request.next().await) {
            return result;
        }
    }
}

fn validation_result(
    validated: &mut Option<Reply>,
    frame: Option<Event<Reply>>,
) -> Option<Result<Reply, String>> {
    let invalid = || "The settings worker sent an invalid reply.".into();
    match frame {
        Some(Event::Reply(reply)) if validated.is_none() => {
            *validated = Some(reply);
            None
        }
        Some(Event::Finished(Ok(()))) => Some(validated.take().ok_or_else(invalid)),
        Some(Event::Finished(Err(error))) => Some(Err(error)),
        _ => Some(Err(invalid())),
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/workers/host/src/settings_client.rs"]
mod tests;
