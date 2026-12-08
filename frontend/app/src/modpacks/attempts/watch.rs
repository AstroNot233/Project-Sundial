// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::{
    downloads::TaskId,
    events::{DesktopEvents, EventView},
    modpacks::{ModpackCancellation, ModpackInstallReply, ModpackProgressEvent, ModpackRequest},
};
use axlauncher_ui::{AsyncApp, Context, Entity, WeakEntity};

use super::{Attempt, AttemptKey, ManualDownloads, ModpackAttempts, Phase};
use crate::event_subscriptions::{LatestSubscription, subscribe_latest};
use crate::modpacks::Progress;

impl ModpackAttempts {
    pub(super) fn start(
        &self,
        key: AttemptKey,
        request: ModpackRequest,
        events: &DesktopEvents,
        retained: (Option<TaskId>, Option<Entity<ManualDownloads>>),
        cx: &mut Context<'_, Self>,
    ) -> Attempt {
        let (task, manual) = retained;
        let folder = request.folder().to_owned();
        let mut cancellation = ModpackCancellation::default();
        let updates = subscribe_latest(events, cancellation.scope(), "modpack-install-progress");
        let reply = self.client.submit(request, &mut cancellation);
        let watcher = cx.spawn(async move |attempts, cx| {
            watch(attempts, key, updates, reply, cx).await;
        });
        Attempt {
            folder,
            task,
            discover: None,
            import_name: None,
            upgrade: None,
            last_percent: None,
            phase: Phase::Running {
                cancellation,
                progress: Progress::default(),
                manual,
            },
            _watcher: watcher,
        }
    }

    fn apply_progress(
        &mut self,
        key: AttemptKey,
        sample: ModpackProgressEvent,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(attempt) = self.attempts.get_mut(&key) else {
            return;
        };
        let Phase::Running { progress, .. } = &mut attempt.phase else {
            return;
        };
        let task = sample.task.or(attempt.task);
        let changed = progress.update(sample) || task != attempt.task;
        attempt.task = task;
        if let Some(percent) = progress.percent() {
            attempt.last_percent = Some(percent);
        }
        if changed {
            self.changed(key, cx);
        }
    }
}

async fn watch(
    attempts: WeakEntity<ModpackAttempts>,
    key: AttemptKey,
    mut updates: LatestSubscription<EventView<ModpackProgressEvent>>,
    mut reply: ModpackInstallReply,
    cx: &mut AsyncApp,
) {
    let result = loop {
        tokio::select! {
            biased;
            result = &mut reply => break result,
            changed = updates.changed() => {
                if !changed {
                    break reply.await;
                }
                if !apply_sample(&attempts, key, updates.latest(), cx) {
                    return;
                }
            }
        }
    };
    if !apply_sample(&attempts, key, updates.try_latest(), cx) {
        return;
    }
    if attempts
        .update(cx, |attempts, cx| {
            if let Some(attempt) = attempts.attempts.get_mut(&key) {
                let outcome = attempt.settle(result, cx);
                attempts.finished(key, outcome, cx);
            }
        })
        .is_err()
    {
        tracing::debug!(?key, "modpack command settled after its registry closed");
    }
}

fn apply_sample(
    attempts: &WeakEntity<ModpackAttempts>,
    key: AttemptKey,
    event: Option<EventView<ModpackProgressEvent>>,
    cx: &mut AsyncApp,
) -> bool {
    event.is_none_or(|event| {
        attempts
            .update(cx, |attempts, cx| {
                attempts.apply_progress(key, *event.payload(), cx)
            })
            .is_ok()
    })
}
