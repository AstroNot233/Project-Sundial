// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    fs,
    sync::{Arc, mpsc},
};

use axlauncher_event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, PostHook, Registration,
};
use axlauncher_state::profile::{self, Game};
use axlauncher_storage::ManagedFile;
use tokio::sync::Semaphore;

use super::*;
use crate::desktop::events::DesktopLifecycle;

const DEADLINE: Duration = Duration::from_secs(5);

fn fixture(data: &DataDir) -> ContentInstance {
    let root = data.path(DataPath::Profiles);
    let directory = profile::create(root, "Mods", Game::new("1.21.11")).unwrap();
    let mods = ManagedFile::InstanceMods.path(&directory);
    fs::create_dir(&mods).unwrap();
    fs::write(mods.join("example.jar"), b"abc").unwrap();
    let entry = profile::discover(root)
        .instances
        .into_iter()
        .find(|entry| entry.directory == directory)
        .unwrap();
    ContentInstance::new(&entry)
}

struct Terminal(mpsc::Sender<ContentRefreshTerminal>);

impl PostHook<ContentRefreshTerminal> for Terminal {
    async fn after(
        &self,
        event: &EventEnvelope<ContentRefreshTerminal>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        let _ = self.0.send(*event.payload());
        Ok(())
    }
}

fn terminals(
    events: &DesktopEvents,
) -> (
    axlauncher_event::ScopedRegistration,
    mpsc::Receiver<ContentRefreshTerminal>,
) {
    let (send, receive) = mpsc::channel();
    let registration = events
        .register(
            EventScope::System,
            Registration::post_hook(
                CallbackOptions::new("content-terminal", 0, DEADLINE),
                Terminal(send),
            ),
        )
        .unwrap();
    (registration, receive)
}

struct Progress {
    send: mpsc::Sender<ContentRefreshEvent>,
    finish: Arc<Semaphore>,
}

impl PostHook<ContentRefreshEvent> for Progress {
    async fn after(
        &self,
        event: &EventEnvelope<ContentRefreshEvent>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        let _ = self.send.send(*event.payload());
        if event.payload().stage == ContentStage::Finishing {
            self.finish.acquire().await.unwrap().forget();
        }
        Ok(())
    }
}

fn pause_finishing(
    events: &DesktopEvents,
    scope: EventScope,
) -> (
    axlauncher_event::ScopedRegistration,
    mpsc::Receiver<ContentRefreshEvent>,
    Arc<Semaphore>,
) {
    let (send, receive) = mpsc::channel();
    let finish = Arc::new(Semaphore::new(0));
    let hook = Progress {
        send,
        finish: Arc::clone(&finish),
    };
    let registration = events
        .register(
            scope,
            Registration::post_hook(CallbackOptions::new("content-progress", 0, DEADLINE), hook),
        )
        .unwrap();
    (registration, receive, finish)
}

fn wait_finishing(receive: &mpsc::Receiver<ContentRefreshEvent>) -> ContentRefreshEvent {
    loop {
        let sample = receive.recv_timeout(DEADLINE).unwrap();
        if sample.stage == ContentStage::Finishing {
            return sample;
        }
    }
}

#[test]
fn running_inventory_and_coalesced_refreshes_share_one_terminal() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instance = fixture(&data);
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let content = DesktopContent::new(data, &events);
    let (_terminal, terminal) = terminals(&events);
    let (_progress, progress, finish) = pause_finishing(&events, content.scope(&instance));
    let ticket = content.refresh(&instance, RefreshMode::Normal).unwrap();
    let first = wait_finishing(&progress);
    assert_eq!(first.terminal, ticket.terminal);
    assert_eq!(first.hashed, 1);
    let list = runtime()
        .unwrap()
        .block_on(content.list(&instance))
        .unwrap();
    assert_eq!(list.refresh, Some(ticket));
    assert_eq!(
        list.entries[0].sha1.as_ref().unwrap().as_str(),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );
    assert_eq!(
        content.refresh(&instance, RefreshMode::Revalidate),
        Ok(ticket)
    );
    finish.add_permits(2);
    let second = wait_finishing(&progress);
    assert!(second.revision > first.revision);
    let completed = terminal.recv_timeout(DEADLINE).unwrap();
    assert_eq!(completed.revision, second.revision);
    assert_eq!(
        completed.outcome,
        RefreshOutcome::Completed(RemoteCoverage::Offline)
    );
    drop(lifecycle);
    assert!(terminal.try_recv().is_err());
    let saved = runtime()
        .unwrap()
        .block_on(content.list(&instance))
        .unwrap();
    assert_eq!(saved.entries, list.entries);
    assert_eq!(saved.refresh, None);
}

#[test]
fn an_instance_with_a_different_uuid_cannot_write_the_cache() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instance = fixture(&data);
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let content = DesktopContent::new(data, &events);
    let (_terminal, terminal) = terminals(&events);
    profile::save(
        instance.directory(),
        &profile::Profile::new("Replacement", None),
    )
    .unwrap();
    content.refresh(&instance, RefreshMode::Normal).unwrap();
    assert_eq!(
        terminal.recv_timeout(DEADLINE).unwrap().outcome,
        RefreshOutcome::Failed(ContentFailure::InstanceChanged)
    );
    assert!(
        !ManagedFile::InstanceContentCache
            .path(instance.directory())
            .exists()
    );
}

#[test]
fn a_dropped_observation_still_delivers_its_reserved_terminal() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let (_hook, terminal) = terminals(&events);
    let slot = events.try_reserve(EventScope::System).unwrap();
    let scope = EventScope::Instance(uuid::Uuid::new_v4());
    drop(observe::ContentObservation::new(events.bus, scope, slot));
    let ended = terminal.recv_timeout(DEADLINE).unwrap();
    assert_eq!(ended.subject, scope);
    assert_eq!(
        ended.outcome,
        RefreshOutcome::Failed(ContentFailure::EndedWithoutOutcome)
    );
}

#[test]
fn folder_release_pauses_admission_until_the_folder_operation_ends() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instance = fixture(&data);
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let content = DesktopContent::new(data, &events);
    let (_terminal, terminal) = terminals(&events);
    let (_progress, progress, finish) = pause_finishing(&events, content.scope(&instance));
    content.refresh(&instance, RefreshMode::Normal).unwrap();
    wait_finishing(&progress);
    assert!(
        content
            .tasks
            .release(instance.directory(), Duration::ZERO)
            .is_err()
    );
    finish.add_permits(1);
    let released = content
        .tasks
        .release(instance.directory(), DEADLINE)
        .unwrap();
    assert_eq!(content.running(&instance), None);
    assert_eq!(
        content.refresh(&instance, RefreshMode::Normal),
        Err(RefreshError::Busy)
    );
    assert_eq!(
        terminal.recv_timeout(DEADLINE).unwrap().outcome,
        RefreshOutcome::Canceled
    );
    drop(released);
    finish.add_permits(1);
    assert!(content.refresh(&instance, RefreshMode::Normal).is_ok());
}

#[test]
fn shutdown_reaps_admitted_refreshes_including_work_waiting_for_a_permit() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let mut lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let content = DesktopContent::new(data.clone(), &events);
    let (_terminal, terminal) = terminals(&events);
    let (first, second) = (fixture(&data), fixture(&data));
    let (_first_hook, first_progress, first_finish) =
        pause_finishing(&events, content.scope(&first));
    let (_second_hook, second_progress, second_finish) =
        pause_finishing(&events, content.scope(&second));
    content.refresh(&first, RefreshMode::Normal).unwrap();
    content.refresh(&second, RefreshMode::Normal).unwrap();
    wait_finishing(&first_progress);
    wait_finishing(&second_progress);
    for _ in 0..6 {
        content
            .refresh(&fixture(&data), RefreshMode::Normal)
            .unwrap();
    }
    assert_eq!(
        content.refresh(&fixture(&data), RefreshMode::Normal),
        Err(RefreshError::Busy)
    );
    let reaper = lifecycle.begin_shutdown().unwrap();
    first_finish.add_permits(1);
    second_finish.add_permits(1);
    for _ in 0..8 {
        assert_eq!(
            terminal.recv_timeout(DEADLINE).unwrap().outcome,
            RefreshOutcome::Canceled
        );
    }
    reaper.join().unwrap();
    assert_eq!(
        content.refresh(&first, RefreshMode::Normal),
        Err(RefreshError::Closed)
    );
}
