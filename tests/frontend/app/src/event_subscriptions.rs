// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::settings::SettingsSnapshot;
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use axlauncher_core::desktop::{
    events::{DesktopEvents, DesktopLifecycle},
    instances::{DesktopInstances, InstanceCommitted, InstanceSelection, InstanceSessionApplied},
    launching::{LaunchFailureKind, LaunchJob, LaunchOutcome, Player},
};
use axlauncher_event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, EventOrigin, EventScope,
    PostHook, Registration, ScopedRegistration,
};
use axlauncher_launch::plan::Session;
use axlauncher_state::profile::{self, Game};
use axlauncher_storage::{DataDir, DataPath};
use axlauncher_ui::{AppContext, Context, Entity};
use gpui::TestAppContext;

use super::*;
use crate::launches;
use axlauncher_core::desktop::instance_discovery::discover_root;
use axlauncher_core::desktop::instance_model::{InstanceId, InstanceRoot};

#[path = "event_subscriptions/delivery.rs"]
mod delivery;

const DEADLINE: Duration = Duration::from_secs(10);

fn create(instances: &DesktopInstances, name: &str) {
    futures::executor::block_on(instances.submit_create(name.into(), Game::new("1.21.11")))
        .unwrap();
}

#[derive(Default)]
struct Recorder {
    commits: Vec<EventScope>,
    selections: Vec<Option<InstanceId>>,
    subscriptions: PanelSubscriptions,
    queued: Option<EventSubscription>,
}

impl Recorder {
    fn bind_commits(
        &mut self,
        events: &DesktopEvents,
        scope: EventScope,
        cx: &mut Context<'_, Self>,
    ) {
        self.subscriptions.rebind(scope);
        let events = events.clone();
        let project = |event: &EventView<InstanceCommitted>| Some(event.scope());
        assert!(self.subscriptions.subscribe_mapped(
            &events,
            "commits",
            project,
            Self::apply_scope,
            cx,
        ));
        assert!(!self.subscriptions.subscribe_mapped(
            &events,
            "commits",
            project,
            Self::apply_scope,
            cx,
        ));
        assert_eq!(self.subscriptions.len(), 1);
    }

    fn bind_selections(
        &mut self,
        events: &DesktopEvents,
        scope: EventScope,
        cx: &mut Context<'_, Self>,
    ) {
        self.subscriptions.rebind(scope);
        let events = events.clone();
        assert!(self.subscriptions.subscribe_latest(
            &events,
            "selections",
            Self::apply_selection,
            cx,
        ));
        assert_eq!(self.subscriptions.len(), 1);
    }

    fn apply_scope(&mut self, scope: EventScope, _: &mut Context<'_, Self>) {
        self.commits.push(scope);
    }

    fn apply_selection(
        &mut self,
        event: &EventView<InstanceSessionApplied>,
        _: &mut Context<'_, Self>,
    ) {
        self.selections.push(event.payload().selected());
    }
}

#[test]
fn panel_subscriptions_rebind_without_duplicates_or_stale_events() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let first_root = tempfile::tempdir().unwrap();
    let second_root = tempfile::tempdir().unwrap();
    let first = instances(first_root.path(), &events);
    let second = instances(second_root.path(), &events);
    let cx = TestAppContext::single();
    let recorder = cx.update(|cx| cx.new(|_| Recorder::default()));
    cx.update(|cx| {
        recorder.update(cx, |recorder, cx| {
            recorder.bind_commits(&events, first.scope(), cx)
        })
    });

    let second_observed = Arc::new(AtomicUsize::new(0));
    let _second_observer = observe_commits(&events, second.scope(), Arc::clone(&second_observed));
    create(&first, "First");
    create(&second, "Other");
    wait_for_count_without_pumping(&second_observed, 1);
    settle(&cx, &recorder, 1);
    assert_eq!(scopes(&cx, &recorder), [first.scope()]);

    cx.update(|cx| {
        recorder.update(cx, |recorder, cx| {
            recorder.bind_commits(&events, second.scope(), cx)
        })
    });
    create(&first, "Leaked");
    create(&second, "Second");
    settle(&cx, &recorder, 2);
    std::thread::sleep(Duration::from_millis(50));
    cx.run_until_parked();
    assert_eq!(scopes(&cx, &recorder), [first.scope(), second.scope()]);
    cx.quit();
}

#[test]
fn dropping_a_panel_subscription_cancels_delivery() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let root = tempfile::tempdir().unwrap();
    let first = instances(root.path(), &events);
    let cx = TestAppContext::single();
    let recorder = cx.update(|cx| cx.new(|_| Recorder::default()));
    let delivered = Arc::new(AtomicUsize::new(0));
    let dropped = Arc::clone(&delivered);
    let apply = move |_: &mut Recorder, _: EventScope, _: &mut Context<'_, Recorder>| {
        dropped.fetch_add(1, Ordering::SeqCst);
    };
    let subscription = cx.update(|cx| {
        recorder.update(cx, |_, cx| {
            let channel = subscribe_mapped::<InstanceCommitted, EventScope>(
                &events,
                first.scope(),
                "dropped-panel",
                |event| Some(event.metadata().scope),
            );
            EventSubscription::from_channel(channel, "dropped-panel", apply, cx)
        })
    });
    drop(subscription);
    let observed = Arc::new(AtomicUsize::new(0));
    let _observer = observe_commits(&events, first.scope(), Arc::clone(&observed));

    create(&first, "After drop");
    wait_for_count(&cx, &observed, 1);
    std::thread::sleep(Duration::from_millis(50));
    cx.run_until_parked();
    assert_eq!(delivered.load(Ordering::SeqCst), 0);
    assert_eq!(observed.load(Ordering::SeqCst), 1);
    cx.quit();
}

#[test]
fn quitting_drains_a_retained_panels_inbox() {
    struct Tracked(Arc<AtomicUsize>);

    impl Drop for Tracked {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let root = tempfile::tempdir().unwrap();
    let instances = instances(root.path(), &events);
    let cx = TestAppContext::single();
    let recorder = cx.update(|cx| cx.new(|_| Recorder::default()));
    let released = Arc::new(AtomicUsize::new(0));
    // Keep a real exact-scope registration; inject the queued value directly
    // so only the quit drain can release it.
    let SubscriptionInbox {
        registration, gate, ..
    } = subscribe_mapped::<InstanceCommitted, u8>(
        &events,
        instances.scope(),
        "quit-release",
        |_| None,
    );
    let (sender, receiver) = tokio::sync::mpsc::channel(1);
    sender.try_send(Tracked(Arc::clone(&released))).unwrap();
    let apply = |_: &mut Recorder, _: Tracked, _: &mut Context<'_, Recorder>| {};
    cx.update(|cx| {
        recorder.update(cx, |recorder, cx| {
            recorder.queued = Some(EventSubscription::from_channel(
                SubscriptionInbox {
                    registration,
                    updates: receiver,
                    gate,
                },
                "quit-release",
                apply,
                cx,
            ));
        })
    });
    assert_eq!(released.load(Ordering::SeqCst), 0);

    cx.quit();

    assert_eq!(
        released.load(Ordering::SeqCst),
        1,
        "quitting must release values queued for a still-retained panel"
    );
    assert!(
        cx.read(|cx| recorder.read(cx).queued.is_some()),
        "the panel outlives the quit hook, so only the quit hook can drain its inbox"
    );
}

#[test]
fn latest_subscriptions_coalesce_a_state_storm() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let root = tempfile::tempdir().unwrap();
    let instances = instances(root.path(), &events);
    let cx = TestAppContext::single();
    let recorder = cx.update(|cx| cx.new(|_| Recorder::default()));
    cx.update(|cx| {
        recorder.update(cx, |recorder, cx| {
            recorder.bind_selections(&events, instances.scope(), cx)
        })
    });
    let observed = Arc::new(AtomicUsize::new(0));
    let _observer = observe_selections(&events, instances.scope(), Arc::clone(&observed));
    let data = DataDir::isolated(root.path()).unwrap();
    let first = InstanceId::from_profile("00000000-0000-0000-0000-000000000001").unwrap();
    let second = InstanceId::from_profile("00000000-0000-0000-0000-000000000002").unwrap();
    for index in 0..32 {
        let (previous, selected) = if index % 2 == 0 {
            (second, first)
        } else {
            (first, second)
        };
        let event = InstanceSelection::prepare(
            &InstanceRoot::Workspace,
            &data.clone().into(),
            &events,
            Some(previous),
            Some(selected),
            EventOrigin::User,
        )
        .unwrap()
        .unwrap();
        event.applied();
    }
    wait_for_count_without_pumping(&observed, 32);
    settle_selections(&cx, &recorder, 1);
    std::thread::sleep(Duration::from_millis(50));
    cx.run_until_parked();
    let selected = cx.read(|cx| recorder.read(cx).selections.clone());
    assert_eq!(selected, [Some(second)]);
    cx.quit();
}

#[test]
fn latest_receiver_keeps_only_the_newest_sample() {
    let (sender, receiver) = tokio::sync::watch::channel(None);
    let mut latest = LatestReceiver::from_receiver(receiver);
    for value in 0..32 {
        sender.send_replace(Some(value));
    }
    assert_eq!(latest.try_latest(), Some(31));
    assert_eq!(latest.try_latest(), None);
}

#[test]
fn a_launch_terminal_keeps_its_own_reliable_channel() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let directory = profile::create(
        data.path(DataPath::Profiles),
        "Launch terminal",
        Game::new("1.21.11"),
    )
    .unwrap();
    let discovered = discover_root(&data, &InstanceRoot::Workspace);
    let entry = discovered
        .instances
        .iter()
        .find(|entry| entry.location().directory() == directory)
        .unwrap();
    let job = LaunchJob::for_instance(&data, entry, "Player".into(), None).unwrap();
    let cx = TestAppContext::single();
    let launch = cx
        .update(|cx| {
            launches::start(
                job,
                directory,
                Player::Offline(Session::offline("Player")),
                SettingsSnapshot::download_options(None),
                &events,
                cx,
            )
        })
        .unwrap();
    let launches::LaunchTask {
        control: _,
        mut updates,
        terminal: (_registration, mut terminal),
        ..
    } = launch;
    let deadline = Instant::now() + DEADLINE;
    let terminal = loop {
        if let Ok(event) = terminal.try_recv() {
            break event;
        }
        assert!(
            Instant::now() < deadline,
            "launch terminal was not delivered"
        );
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(
        terminal.payload().outcome(),
        LaunchOutcome::Failed(LaunchFailureKind::Other)
    );
    let _ = updates.try_latest();
    cx.quit();
}

fn instances(root: &std::path::Path, events: &DesktopEvents) -> DesktopInstances {
    DesktopInstances::new(DataDir::isolated(root).unwrap(), events)
}

fn scopes(cx: &TestAppContext, recorder: &Entity<Recorder>) -> Vec<EventScope> {
    cx.read(|cx| recorder.read(cx).commits.clone())
}

fn settle(cx: &TestAppContext, recorder: &Entity<Recorder>, expected: usize) {
    let deadline = Instant::now() + DEADLINE;
    while Instant::now() < deadline {
        cx.run_until_parked();
        if cx.read(|cx| recorder.read(cx).commits.len()) >= expected {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("commits did not reach the panel");
}

fn settle_selections(cx: &TestAppContext, recorder: &Entity<Recorder>, expected: usize) {
    let deadline = Instant::now() + DEADLINE;
    while Instant::now() < deadline {
        cx.run_until_parked();
        if cx.read(|cx| recorder.read(cx).selections.len()) >= expected {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("selections did not reach the panel");
}

fn wait_for_count(cx: &TestAppContext, count: &AtomicUsize, expected: usize) {
    let deadline = Instant::now() + DEADLINE;
    while Instant::now() < deadline {
        cx.run_until_parked();
        if count.load(Ordering::SeqCst) >= expected {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("event was not dispatched");
}

fn wait_for_count_without_pumping(count: &AtomicUsize, expected: usize) {
    let deadline = Instant::now() + DEADLINE;
    while Instant::now() < deadline {
        if count.load(Ordering::SeqCst) >= expected {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("events were not dispatched");
}

fn observe_commits(
    events: &DesktopEvents,
    scope: EventScope,
    count: Arc<AtomicUsize>,
) -> ScopedRegistration {
    struct Count(Arc<AtomicUsize>);

    impl PostHook<InstanceCommitted> for Count {
        async fn after(
            &self,
            _: &EventEnvelope<InstanceCommitted>,
            _: DispatchOutcome,
        ) -> Result<(), CallbackError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    events
        .register(
            scope,
            Registration::post_hook(
                CallbackOptions::new("dropped-panel-observer", 0, DEADLINE),
                Count(count),
            ),
        )
        .unwrap()
}

fn observe_selections(
    events: &DesktopEvents,
    scope: EventScope,
    count: Arc<AtomicUsize>,
) -> ScopedRegistration {
    struct Count(Arc<AtomicUsize>);

    impl PostHook<InstanceSessionApplied> for Count {
        async fn after(
            &self,
            _: &EventEnvelope<InstanceSessionApplied>,
            _: DispatchOutcome,
        ) -> Result<(), CallbackError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    events
        .register(
            scope,
            Registration::post_hook(
                CallbackOptions::new("selection-storm-observer", 0, DEADLINE),
                Count(count),
            ),
        )
        .unwrap()
}
