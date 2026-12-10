// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::{NonZeroU16, NonZeroUsize};
use std::time::Duration;

use crate::{BackendScheduler, Limits};
use axlauncher_event::{
    EventCategory, EventEnvelope, EventId, EventOrigin, EventPayload, EventScope, LifecyclePhase,
};
use axlauncher_scheduler::{CallbackOptions, SchedulerError};
use tokio::sync::oneshot;
use uuid::Uuid;

#[derive(Debug, Clone, Copy)]
struct Marker;

impl EventPayload for Marker {
    const CATEGORY: EventCategory = EventCategory::System;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

fn backend() -> BackendScheduler {
    BackendScheduler::new(tokio::runtime::Handle::current(), Limits::default())
}

fn new_id() -> EventId {
    EventEnvelope::new(EventScope::System, EventOrigin::User, Marker)
        .metadata()
        .id
}

#[derive(Debug, PartialEq, Eq)]
enum QueryError {
    InvalidArchive,
    Scheduler(SchedulerError),
}

impl From<SchedulerError> for QueryError {
    fn from(error: SchedulerError) -> Self {
        Self::Scheduler(error)
    }
}

#[tokio::test(start_paused = true)]
async fn query_errors_are_not_deadlines() {
    let backend = backend();
    let query = || EventEnvelope::new(EventScope::System, EventOrigin::User, Marker);
    let options = CallbackOptions::new("inspect", 0, Duration::from_secs(1));
    let reply = backend.query(query(), options, |_| async {
        Err::<(), _>(QueryError::InvalidArchive)
    });
    assert_eq!(reply.await, Err(QueryError::InvalidArchive));

    let reply = backend.query(query(), options, |_| {
        std::future::pending::<Result<(), QueryError>>()
    });
    assert_eq!(
        reply.await,
        Err(QueryError::Scheduler(SchedulerError::TimedOut("inspect")))
    );
}

#[tokio::test]
async fn dropping_a_query_reply_stops_the_read_and_frees_its_lane() {
    let backend = backend();
    let options = CallbackOptions::new("catalog", 0, Duration::from_secs(60));
    let (held, stopped) = oneshot::channel::<()>();
    let query = EventEnvelope::new(EventScope::System, EventOrigin::User, Marker);
    let reply = backend.query(query, options, move |_| async move {
        let _held = held;
        std::future::pending::<Result<(), QueryError>>().await
    });
    tokio::task::yield_now().await;
    drop(reply);
    let stopped = tokio::time::timeout(Duration::from_secs(5), stopped).await;
    assert!(stopped.unwrap().is_err(), "the read future was dropped");
    let query = EventEnvelope::new(EventScope::System, EventOrigin::User, Marker);
    let next = backend.query(query, options, |_| async { Ok::<_, QueryError>(7) });
    assert_eq!(next.await, Ok(7));
}

#[tokio::test(start_paused = true)]
async fn an_admitted_commit_keeps_its_lane_and_drains_after_its_reply_is_dropped() {
    let backend = backend();
    let envelope = || EventEnvelope::new(EventScope::System, EventOrigin::User, Marker);
    let (started, entered) = oneshot::channel();
    let (release, wait) = oneshot::channel();
    let (published, delivered) = oneshot::channel();
    let reply = backend.commit(envelope().metadata(), async move {
        started.send(()).unwrap();
        wait.await.unwrap();
        published.send(()).unwrap();
        Ok::<_, QueryError>(())
    });
    entered.await.unwrap();
    drop(reply);

    let mut next = backend.commit(envelope().metadata(), async { Ok::<_, QueryError>(7) });
    backend.close();
    let past_query_deadline = Duration::from_secs(60);
    assert!(
        tokio::time::timeout(past_query_deadline, &mut next)
            .await
            .is_err()
    );
    assert!(
        tokio::time::timeout(past_query_deadline, backend.drained())
            .await
            .is_err()
    );
    release.send(()).unwrap();
    delivered.await.unwrap();
    assert_eq!(next.await, Ok(7));
    backend.drained().await;
}

#[tokio::test]
async fn one_scope_runs_in_submission_order_and_other_scopes_run_concurrently() {
    let backend = backend();
    let scope = EventScope::Root(Uuid::new_v4());
    let other = EventScope::Root(Uuid::new_v4());
    let (release, wait) = oneshot::channel();
    let (started, mut events) = tokio::sync::mpsc::channel(3);
    let first = started.clone();
    backend
        .enqueue(scope, new_id(), async move {
            let _ = first.send(1).await;
            let _ = wait.await;
        })
        .unwrap();
    let second = started.clone();
    backend
        .enqueue(scope, new_id(), async move {
            let _ = second.send(2).await;
        })
        .unwrap();
    let third = started;
    backend
        .enqueue(other, new_id(), async move {
            let _ = third.send(3).await;
        })
        .unwrap();
    assert_eq!(events.recv().await, Some(1));
    assert_eq!(events.recv().await, Some(3));
    assert!(
        tokio::time::timeout(Duration::from_millis(25), events.recv())
            .await
            .is_err(),
        "the second same-scope command must wait for the first"
    );
    let _ = release.send(());
    assert_eq!(events.recv().await, Some(2));
    backend.close();
    tokio::time::timeout(Duration::from_secs(1), backend.drained())
        .await
        .expect("lanes drain");
}

#[tokio::test]
async fn close_rejects_new_commands_and_drained_waits_for_admitted_ones() {
    let backend = backend();
    let (started, started_rx) = oneshot::channel();
    let (release, wait) = oneshot::channel();
    backend
        .enqueue(EventScope::System, new_id(), async move {
            let _ = started.send(());
            let _ = wait.await;
        })
        .unwrap();
    started_rx.await.unwrap();
    backend.close();
    assert_eq!(
        backend.enqueue(EventScope::System, new_id(), async {}),
        Err(SchedulerError::Closed)
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(25), backend.drained())
            .await
            .is_err()
    );
    let _ = release.send(());
    tokio::time::timeout(Duration::from_secs(1), backend.drained())
        .await
        .expect("admitted command drains");
}

#[tokio::test]
async fn admission_limits_reject_full_lanes_and_active_scope_overflow() {
    let limits = Limits::new(
        NonZeroUsize::new(1).unwrap(),
        NonZeroUsize::new(1).unwrap(),
        NonZeroUsize::new(16).unwrap(),
    );
    let backend = BackendScheduler::new(tokio::runtime::Handle::current(), limits);
    let (release, wait) = oneshot::channel();
    backend
        .enqueue(EventScope::System, new_id(), async move {
            let _ = wait.await;
        })
        .unwrap();
    assert_eq!(
        backend.enqueue(EventScope::Root(Uuid::new_v4()), new_id(), async {}),
        Err(SchedulerError::Busy)
    );
    let _ = release.send(());
    backend.close();
    tokio::time::timeout(Duration::from_secs(1), backend.drained())
        .await
        .expect("lane drains");

    let limits = Limits::new(
        NonZeroUsize::new(2).unwrap(),
        NonZeroUsize::new(1).unwrap(),
        NonZeroUsize::new(16).unwrap(),
    );
    let backend = BackendScheduler::new(tokio::runtime::Handle::current(), limits);
    let scope = EventScope::Root(Uuid::new_v4());
    let (started, started_rx) = oneshot::channel();
    let (release, wait) = oneshot::channel();
    backend
        .enqueue(scope, new_id(), async move {
            let _ = started.send(());
            let _ = wait.await;
        })
        .unwrap();
    started_rx.await.unwrap();
    backend.enqueue(scope, new_id(), async {}).unwrap();
    assert_eq!(
        backend.enqueue(scope, new_id(), async {}),
        Err(SchedulerError::Busy)
    );
    let _ = release.send(());
    backend.close();
    tokio::time::timeout(Duration::from_secs(1), backend.drained())
        .await
        .expect("scope drains");
}

#[tokio::test]
async fn a_duplicate_event_id_is_rejected_while_pending_and_after_completion() {
    let backend = backend();
    let id = new_id();
    let (release, wait) = oneshot::channel();
    backend
        .enqueue(EventScope::System, id, async move {
            let _ = wait.await;
        })
        .unwrap();
    assert_eq!(
        backend.enqueue(EventScope::System, id, async {}),
        Err(SchedulerError::Duplicate)
    );
    let _ = release.send(());
    tokio::time::sleep(Duration::from_millis(25)).await;
    assert_eq!(
        backend.enqueue(EventScope::System, id, async {}),
        Err(SchedulerError::Duplicate)
    );
    backend.close();
    tokio::time::timeout(Duration::from_secs(1), backend.drained())
        .await
        .expect("lane drains");
}

#[tokio::test]
async fn a_panicking_job_retires_its_lane_and_keeps_later_jobs_running() {
    let backend = backend();
    let (started, started_rx) = oneshot::channel();
    backend
        .enqueue(EventScope::System, new_id(), async {
            panic!("worker panic");
        })
        .unwrap();
    backend
        .enqueue(EventScope::System, new_id(), async move {
            let _ = started.send(());
        })
        .unwrap();
    started_rx.await.unwrap();
    backend.close();
    tokio::time::timeout(Duration::from_secs(1), backend.drained())
        .await
        .expect("lane drains after a panic");
}
