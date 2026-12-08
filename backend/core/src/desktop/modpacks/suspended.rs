use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::oneshot;
use uuid::Uuid;

use super::ModpackResume;
use super::install::PendingInstall;
use super::options::AwaitingOptions;
use super::{request::ResumeChoice, upgrade::AwaitingReview};
use crate::desktop::events::DesktopEvents;

#[derive(Clone, Default)]
pub(super) struct Suspended(Arc<Mutex<HashMap<Uuid, SuspendedAttempt>>>);

pub(super) enum SuspendedAttempt {
    Files(Box<PendingInstall>),
    Options(Box<AwaitingOptions>),
    Review(Box<AwaitingReview>),
}

impl From<PendingInstall> for SuspendedAttempt {
    fn from(install: PendingInstall) -> Self {
        Self::Files(Box::new(install))
    }
}

impl SuspendedAttempt {
    fn identity(&self) -> (crate::desktop::downloads::TaskId, bool, bool) {
        match self {
            Self::Files(pending) => {
                let (task, minecraft) = pending.identity();
                (task, minecraft, pending.is_upgrade())
            }
            Self::Options(pending) => (
                pending.owner.id(),
                pending.minecraft.is_some()
                    || pending
                        .upgrade
                        .as_ref()
                        .is_some_and(super::upgrade::UpgradeTarget::is_native),
                pending.upgrade.is_some(),
            ),
            Self::Review(pending) => (pending.waiting.owner.id(), pending.is_native(), true),
        }
    }

    fn cancellation(&self) -> axlauncher_worker::Cancellation {
        match self {
            Self::Files(pending) => pending.task_cancellation(),
            Self::Options(pending) => pending.owner.cancellation(),
            Self::Review(pending) => pending.waiting.owner.cancellation(),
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
        let (task, minecraft, upgrade) = pending.identity();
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
            upgrade,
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

    pub(super) fn take(
        &self,
        resume: &ModpackResume,
        choice: &ResumeChoice,
    ) -> Option<SuspendedAttempt> {
        let mut attempts = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let valid = match (attempts.get(&resume.key)?, choice) {
            (SuspendedAttempt::Options(_), ResumeChoice::Options(_))
            | (
                SuspendedAttempt::Review(_),
                ResumeChoice::Review(_) | ResumeChoice::EditUpgradeOptions,
            ) => true,
            (SuspendedAttempt::Files(pending), ResumeChoice::Files { skip_manual }) => {
                !skip_manual || !pending.is_upgrade()
            }
            _ => false,
        };
        if !valid {
            return None;
        }
        attempts.remove(&resume.key)
    }
}
