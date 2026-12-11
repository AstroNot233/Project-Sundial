// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    fs,
    sync::{Arc, mpsc},
    time::SystemTime,
};

use axlauncher_content_index::{CacheRow, ContentPath, FileStamp, unix_nanos};
use axlauncher_event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, EventScope, PostHook,
    Registration,
};
use axlauncher_storage::{DataDir, ManagedFile};
use tokio::sync::Semaphore;

use super::*;
use crate::desktop::content::{
    ContentOperationKind, ContentOperationTerminal, RefreshMode, RefreshOutcome, runtime,
    tests::{DEADLINE, fixture, pause_finishing, terminals, wait_finishing},
};
use crate::desktop::events::{DesktopEvents, DesktopLifecycle};

const FIRST: &str = "mods/example.jar";
const SECOND: &str = "mods/another.jar";

#[test]
fn revealing_requires_a_current_indexed_regular_mod() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instance = fixture(&data);
    let lifecycle = DesktopLifecycle::start().unwrap();
    let content = crate::desktop::bootstrap::content_client(&lifecycle.events()).bind(data);
    assert!(content.entry_path(&instance, FIRST).is_err());
    selections(&instance);
    let file = content.entry_path(&instance, FIRST).unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"abc");
    assert_eq!(
        file.parent(),
        Some(content.mods_path(&instance).unwrap().as_path())
    );
    assert!(
        content
            .entry_path(&instance, "mods/../example.jar")
            .is_err()
    );
    fs::remove_file(file).unwrap();
    assert!(content.entry_path(&instance, FIRST).is_err());
}

fn selections(instance: &ContentInstance) -> Vec<ContentSelection> {
    let mods = ManagedFile::InstanceMods.path(instance.directory());
    fs::write(mods.join("another.jar"), b"def").unwrap();
    let rows = [FIRST, SECOND]
        .into_iter()
        .map(|name| {
            let metadata = instance.directory().join(name).metadata().unwrap();
            let stamp = FileStamp {
                size: metadata.len(),
                mtime_ns: unix_nanos(metadata.modified().unwrap()).unwrap(),
            };
            (
                ContentPath::new(name.into()).unwrap(),
                CacheRow { stamp, sha1: None },
            )
        })
        .collect();
    Cache::default()
        .save(
            &instance.cache_path(),
            &rows,
            unix_nanos(SystemTime::now()).unwrap(),
            false,
        )
        .unwrap();
    [FIRST, SECOND]
        .into_iter()
        .map(|name| ContentSelection {
            relative_path: name.into(),
            sha1: None,
        })
        .collect()
}

struct PauseTerminal {
    send: mpsc::Sender<ContentOperationTerminal>,
    finish: Arc<Semaphore>,
}

impl PostHook<ContentOperationTerminal> for PauseTerminal {
    async fn after(
        &self,
        event: &EventEnvelope<ContentOperationTerminal>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.send.send(*event.payload()).unwrap();
        self.finish.acquire().await.unwrap().forget();
        Ok(())
    }
}

fn pause_operation(
    events: &DesktopEvents,
) -> (
    axlauncher_event::ScopedRegistration,
    mpsc::Receiver<ContentOperationTerminal>,
    Arc<Semaphore>,
) {
    let (send, receive) = mpsc::channel();
    let finish = Arc::new(Semaphore::new(0));
    let hook = PauseTerminal {
        send,
        finish: Arc::clone(&finish),
    };
    let registration = events
        .register(
            EventScope::System,
            Registration::post_hook(CallbackOptions::new("pause-removal", 0, DEADLINE), hook),
        )
        .unwrap();
    (registration, receive, finish)
}

#[test]
fn two_files_are_removed_before_the_terminal_and_private_result() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instance = fixture(&data);
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let content = crate::desktop::bootstrap::content_client(&events).bind(data);
    let (_hook, terminal, finish) = pause_operation(&events);
    let (_refresh_hook, refreshments) = terminals(&events);
    let operation = content
        .remove(&instance, selections(&instance), ContentRemoval::Permanent)
        .unwrap();
    let (send, report) = mpsc::channel();
    runtime().unwrap().spawn(async move {
        let _ = send.send(operation.result().await);
    });

    let completed = terminal.recv_timeout(DEADLINE).unwrap();
    assert_eq!(completed.subject, content.scope(&instance));
    assert_eq!(completed.kind, ContentOperationKind::Remove);
    assert_eq!(
        completed.outcome,
        OperationOutcome::Completed {
            succeeded: 2,
            failed: 0
        }
    );
    assert!(report.try_recv().is_err());
    for path in [FIRST, SECOND] {
        assert!(!instance.directory().join(path).exists());
    }
    let list = runtime()
        .unwrap()
        .block_on(content.list(&instance))
        .unwrap();
    assert!(list.revision >= completed.revision);
    assert!(list.entries.is_empty());
    finish.add_permits(1);
    let output = report.recv_timeout(DEADLINE).unwrap().unwrap();
    assert_eq!(output.revision, completed.revision);
    let report = output.report;
    assert_eq!(report.items.len(), 2);
    assert!(report.items.iter().all(|item| item.outcome == RemovalOutcome::Removed(RemovedContent::PermanentlyDeleted)));
    assert!(
        refreshments
            .recv_timeout(std::time::Duration::from_millis(500))
            .is_err(),
        "a removal changes no remote metadata, so it starts no refresh"
    );
    assert!(terminal.try_recv().is_err());
}

#[test]
fn a_changed_file_does_not_prevent_removing_other_files() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instance = fixture(&data);
    let lifecycle = DesktopLifecycle::start().unwrap();
    let content = crate::desktop::bootstrap::content_client(&lifecycle.events()).bind(data);
    let selections = selections(&instance);
    fs::write(instance.directory().join(FIRST), b"different").unwrap();
    let operation = content
        .remove(&instance, selections, ContentRemoval::Permanent)
        .unwrap();
    let report = runtime()
        .unwrap()
        .block_on(operation.result())
        .unwrap()
        .report;
    assert_eq!(report.items[0].outcome, RemovalOutcome::Changed);
    assert_eq!(
        report.items[1].outcome,
        RemovalOutcome::Removed(RemovedContent::PermanentlyDeleted)
    );
    assert_eq!(
        fs::read(instance.directory().join(FIRST)).unwrap(),
        b"different"
    );
}

#[test]
fn a_running_instance_refuses_removal() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instance = fixture(&data);
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let content = crate::desktop::bootstrap::content_client(&events).bind(data);
    let _hold = events
        .content_tasks()
        .hold_running(instance.directory())
        .unwrap();
    assert!(matches!(
        content.remove(&instance, selections(&instance), ContentRemoval::Permanent),
        Err(OperationError::Running)
    ));
    assert!(instance.directory().join(FIRST).is_file());
}

#[test]
fn an_active_refresh_settles_before_removal() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instance = fixture(&data);
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let content = crate::desktop::bootstrap::content_client(&events).bind(data);
    let (_terminal, terminal) = terminals(&events);
    let (progress_hook, progress, finish) = pause_finishing(&events, content.scope(&instance));
    content.refresh(&instance, RefreshMode::Normal).unwrap();
    wait_finishing(&progress);
    let stop = content.tasks.refresh_stop_for_test(&instance);
    let operation = content
        .remove(&instance, vec![], ContentRemoval::Permanent)
        .unwrap();
    assert!(matches!(
        content.remove(&instance, vec![], ContentRemoval::Permanent),
        Err(OperationError::Busy)
    ));
    let deadline = std::time::Instant::now() + DEADLINE;
    while !stop.is_cancelled() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    drop(progress_hook);
    finish.add_permits(1);
    assert_eq!(
        terminal.recv_timeout(DEADLINE).unwrap().outcome,
        RefreshOutcome::Canceled
    );
    assert!(runtime().unwrap().block_on(operation.result()).is_ok());
}
