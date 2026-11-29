// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{path::Path, sync::mpsc, time::Duration};

use axlauncher_core::desktop::{
    events::{DesktopEvents, DesktopLifecycle},
    instances::DesktopInstances,
};
use axlauncher_core::event::{
    CallbackError, CallbackOptions, DeliveryAttempt, DispatchOutcome, EventHandler, HandlerOutcome,
    PostHook, Registration,
};
use axlauncher_core::state::profile::{Game, discover};
use axlauncher_core::storage::{DataDir, DataPath};
use axlauncher_ui::{AppContext, Entity, Palette, WindowOptions, kit};
use gpui::TestAppContext;

use super::*;
use crate::{Startup, load_at};

const DEADLINE: Duration = Duration::from_secs(5);

fn desktop(cx: &TestAppContext, data: DataDir, events: DesktopEvents) -> Entity<RootView> {
    let startup = Startup {
        palette: Palette::Dark,
        profiles: discover(data.path(DataPath::Profiles)),
        loaded: load_at(data),
        events,
    };
    cx.update(|cx| {
        Palette::Dark.install(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| RootView::new(startup, window, cx))
        })
        .unwrap()
        .1
    })
}

struct RetryRemoval;

impl EventHandler<InstanceCommitted> for RetryRemoval {
    async fn handle(
        &self,
        event: &EventEnvelope<InstanceCommitted>,
        attempt: DeliveryAttempt,
    ) -> Result<HandlerOutcome, CallbackError> {
        if matches!(event.payload().change(), InstanceChange::Removed(_))
            && attempt.number.get() == 1
        {
            return Err(CallbackError::Retryable);
        }
        Ok(HandlerOutcome::Continue)
    }
}

struct Commits(mpsc::Sender<EventEnvelope<InstanceCommitted>>);

impl PostHook<InstanceCommitted> for Commits {
    async fn after(
        &self,
        event: &EventEnvelope<InstanceCommitted>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0.send(event.clone()).unwrap();
        Ok(())
    }
}

#[test]
fn committed_removal_refreshes_the_list_once_and_ignores_older_delivery() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instances = DesktopInstances::new(data.clone(), &events);
    let scope = instances.scope();
    let _retry = events
        .register(
            scope,
            Registration::handler(
                CallbackOptions::new("retry-removal-test", 0, DEADLINE),
                RetryRemoval,
            ),
        )
        .unwrap();
    let first = instances.create("First", Game::new("1.21.11")).unwrap();
    let last = instances.create("Second", Game::new("1.21.11")).unwrap();
    let foreign = DesktopInstances::new(
        DataDir::isolated(root.path().join("foreign")).unwrap(),
        &events,
    );
    let foreign_profile = foreign.create("Other", Game::new("1.21.11")).unwrap();
    let cx = TestAppContext::single();
    let view = desktop(&cx, data, events.clone());
    cx.run_until_parked();
    assert!(instances.delete(&first, id(&foreign_profile)).is_err());
    assert_selection(&cx, &view, Some(&first));

    let (sent, received) = mpsc::channel();
    // The observer runs after the real GPUI bridge has accepted the commit.
    let _observe = events
        .register(
            scope,
            Registration::post_hook(
                CallbackOptions::new("test-commit", -1, DEADLINE),
                Commits(sent),
            ),
        )
        .unwrap();
    let old = remove(&instances, &first, &received);
    cx.run_until_parked();
    assert_selection(&cx, &view, Some(&last));
    let recent = remove(&instances, &last, &received);
    cx.run_until_parked();
    assert_selection(&cx, &view, None);
    let unrelated = instances.create("Unrelated", Game::new("1.21.11")).unwrap();
    let foreign = EventEnvelope::new(foreign.scope(), EventOrigin::User, *recent.payload());
    assert_ignores_deliveries(&cx, &view, &unrelated, [recent, old, foreign]);
    cx.quit();
}

fn assert_ignores_deliveries(
    cx: &TestAppContext,
    view: &Entity<RootView>,
    unrelated: &Path,
    deliveries: [EventEnvelope<InstanceCommitted>; 3],
) {
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            // A second discovery would load the unrelated profile from disk.
            deliveries
                .iter()
                .for_each(|event| view.instance_committed(event, cx));
            assert!(view.instances.find(unrelated).is_none());
            assert!(view.instances.selected().is_none());
        })
    });
}

fn assert_selection(cx: &TestAppContext, view: &Entity<RootView>, directory: Option<&Path>) {
    let selected = cx.read(|cx| view.read(cx).selected_instance_id());
    assert_eq!(selected.as_deref(), directory.map(id));
}

fn id(directory: &Path) -> &str {
    directory.file_name().unwrap().to_str().unwrap()
}

fn remove(
    instances: &DesktopInstances,
    directory: &Path,
    received: &mpsc::Receiver<EventEnvelope<InstanceCommitted>>,
) -> EventEnvelope<InstanceCommitted> {
    let removal = instances.delete(directory, id(directory)).unwrap();
    loop {
        let event = received.recv_timeout(DEADLINE).unwrap();
        if event.payload().change() == InstanceChange::Removed(removal) {
            return event;
        }
    }
}
