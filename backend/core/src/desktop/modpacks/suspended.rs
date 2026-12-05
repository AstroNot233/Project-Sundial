use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::oneshot;
use uuid::Uuid;

use super::ModpackResume;
use super::install::PendingInstall;
use crate::desktop::events::DesktopEvents;

#[derive(Clone, Default)]
pub(super) struct Suspended(Arc<Mutex<HashMap<Uuid, PendingInstall>>>);

impl Suspended {
    pub(super) fn keep(&self, pending: PendingInstall, events: &DesktopEvents) -> ModpackResume {
        let (task, minecraft) = pending.identity();
        let key = Uuid::new_v4();
        let (lease, released) = oneshot::channel();
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, pending);
        events.spawn_cleanup(self.clone().release(key, released));
        ModpackResume {
            key,
            _lease: Arc::new(lease),
            minecraft,
            task,
        }
    }

    async fn release(self, key: Uuid, released: oneshot::Receiver<()>) {
        drop(released.await);
        let pending = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&key);
        if let Err(error) = tokio::task::spawn_blocking(move || drop(pending)).await {
            tracing::error!(%error, "could not release suspended modpack staging");
        }
    }

    pub(super) fn take(&self, resume: &ModpackResume) -> Option<PendingInstall> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&resume.key)
    }
}
