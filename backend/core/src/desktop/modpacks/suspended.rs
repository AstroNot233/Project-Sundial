use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::oneshot;
use uuid::Uuid;

use super::ModpackResume;
use super::install::PendingInstall;
use super::options::AwaitingOptions;
use crate::desktop::events::DesktopEvents;

#[derive(Clone, Default)]
pub(super) struct Suspended(Arc<Mutex<HashMap<Uuid, SuspendedAttempt>>>);

pub(super) enum SuspendedAttempt {
    Files(Box<PendingInstall>),
    Options(Box<AwaitingOptions>),
}

impl From<PendingInstall> for SuspendedAttempt {
    fn from(install: PendingInstall) -> Self {
        Self::Files(Box::new(install))
    }
}

impl SuspendedAttempt {
    fn identity(&self) -> (crate::desktop::downloads::TaskId, bool) {
        match self {
            Self::Files(pending) => pending.identity(),
            Self::Options(pending) => (pending.owner.id(), pending.minecraft.is_some()),
        }
    }

    fn cancellation(&self) -> axlauncher_worker::Cancellation {
        match self {
            Self::Files(pending) => pending.task_cancellation(),
            Self::Options(pending) => pending.owner.cancellation(),
        }
    }
}

impl Suspended {
    pub(super) fn keep(
        &self,
        pending: impl Into<SuspendedAttempt>,
        events: &DesktopEvents,
    ) -> ModpackResume {
        let pending = pending.into();
        let (task, minecraft) = pending.identity();
        let cancellation = pending.cancellation();
        let key = Uuid::new_v4();
        let (lease, released) = oneshot::channel();
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, pending);
        events.spawn_cleanup(self.clone().release(key, released, cancellation));
        ModpackResume {
            key,
            _lease: Arc::new(lease),
            minecraft,
            task,
        }
    }

    async fn release(
        self,
        key: Uuid,
        released: oneshot::Receiver<()>,
        cancellation: axlauncher_worker::Cancellation,
    ) {
        tokio::select! {
            _ = released => {},
            () = cancellation.cancelled() => {},
        }
        let pending = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&key);
        if let Err(error) = tokio::task::spawn_blocking(move || drop(pending)).await {
            tracing::error!(%error, "could not release suspended modpack staging");
        }
    }

    pub(super) fn take(&self, resume: &ModpackResume, options: bool) -> Option<SuspendedAttempt> {
        let mut attempts = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let is_options = matches!(attempts.get(&resume.key)?, SuspendedAttempt::Options(_));
        if options != is_options {
            return None;
        }
        attempts.remove(&resume.key)
    }
}
