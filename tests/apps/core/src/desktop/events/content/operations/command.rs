// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;

use axlauncher_scheduler_backend::Cancellation;

use crate::desktop::{bootstrap::content_client, events::DesktopLifecycle};

use super::*;
use crate::desktop::content::{
    RefreshMode,
    tests::{DEADLINE, fixture, pause_finishing, wait_finishing},
};

struct Fixture {
    _root: tempfile::TempDir,
    _lifecycle: DesktopLifecycle,
    events: crate::desktop::events::DesktopEvents,
    content: crate::desktop::content::DesktopContent,
    instance: ContentInstance,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let data = DataDir::isolated(root.path()).unwrap();
        let instance = fixture(&data);
        let lifecycle = DesktopLifecycle::start().unwrap();
        let events = lifecycle.events();
        let content = content_client(&events).bind(data);
        Self {
            _root: root,
            _lifecycle: lifecycle,
            events,
            content,
            instance,
        }
    }

    fn assert_file_untouched(&self) {
        assert_eq!(
            fs::read(self.instance.game_directory().join("mods/example.jar")).unwrap(),
            b"abc"
        );
    }
}

#[test]
fn a_cancelled_command_releases_its_hold_before_any_write() {
    let fixture = Fixture::new();
    let content = &fixture.content;
    let instance = &fixture.instance;
    let (progress, samples, finish) = pause_finishing(&fixture.events, content.scope(instance));
    content.refresh(instance, RefreshMode::Normal).unwrap();
    wait_finishing(&samples);
    let entries = runtime()
        .unwrap()
        .block_on(content.list(instance))
        .unwrap()
        .entries;
    let cancellation = Cancellation::default();
    let reply = content
        .submit_request(
            instance,
            ContentRequest::Remove(
                entries.iter().map(ContentSelection::from).collect(),
                ContentRemoval::Permanent,
            ),
            cancellation.clone(),
        )
        .unwrap();
    assert!(matches!(
        content.remove(instance, Vec::new(), ContentRemoval::Permanent),
        Err(OperationError::Busy)
    ));
    cancellation.cancel();
    let outcome = runtime().unwrap().block_on(reply);
    assert!(matches!(outcome, Err(OperationError::Cancelled)));
    fixture.assert_file_untouched();
    drop(
        content
            .tasks
            .admit_operation(instance.game_directory())
            .unwrap(),
    );
    drop(progress);
    finish.add_permits(1);
}

#[test]
fn shutdown_drains_a_command_waiting_for_refresh_without_waiting_for_the_refresh() {
    let fixture = Fixture::new();
    let content = &fixture.content;
    let instance = &fixture.instance;
    let (progress, samples, finish) = pause_finishing(&fixture.events, content.scope(instance));
    content.refresh(instance, RefreshMode::Normal).unwrap();
    wait_finishing(&samples);
    let reply = content
        .remove(instance, Vec::new(), ContentRemoval::Permanent)
        .unwrap();
    fixture.events.close_commands();
    fixture.events.close_content();
    runtime().unwrap().block_on(async {
        tokio::time::timeout(DEADLINE / 2, fixture.events.drain_commands())
            .await
            .unwrap();
        assert!(matches!(
            reply.result().await,
            Err(OperationError::Cancelled)
        ));
    });
    fixture.assert_file_untouched();
    drop(progress);
    finish.add_permits(1);
}

#[tokio::test]
async fn rejected_terminal_capacity_releases_the_directory_hold() {
    use axlauncher_event::{BusConfig, EventBus, EventScope};
    use std::num::{NonZeroU8, NonZeroUsize};

    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instance = fixture(&data);
    let bus = EventBus::new(BusConfig::new(
        NonZeroUsize::MIN,
        NonZeroUsize::MIN,
        NonZeroUsize::MIN,
        NonZeroUsize::MIN,
        NonZeroU8::MIN,
    ))
    .unwrap();
    let events =
        crate::desktop::events::DesktopEvents::with_bus(bus, &tokio::runtime::Handle::current());
    let slot = events.try_reserve(EventScope::System).unwrap();
    let content = content_client(&events).bind(data);
    assert!(matches!(
        content.remove(&instance, Vec::new(), ContentRemoval::Permanent),
        Err(OperationError::Busy)
    ));
    drop(slot);
    drop(
        content
            .tasks
            .admit_operation(instance.game_directory())
            .unwrap(),
    );
}
