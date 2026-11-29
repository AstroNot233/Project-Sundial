// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::mpsc;

use axlauncher_core::desktop::accounts::{
    AccountEvent, AccountScope, CommittedChange, LauncherId, for_root,
};
use axlauncher_core::desktop::events::{DesktopEvents, DesktopLifecycle};
use axlauncher_core::event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, PostHook, Registration,
    ScopedRegistration,
};
use axlauncher_worker::accounts::AccountSnapshot;

use super::*;

pub(super) async fn assert_added(request: &mut Request<Reply>, launcher: LauncherId) {
    assert!(matches!(
        request.next().await,
        Some(Event::Reply(Reply::Committed(CommittedChange::OfflineAdded(key))))
            if key.launcher() == launcher
    ));
    assert_account(request).await;
}

pub(super) async fn assert_account(read: &mut Request<Reply>) {
    let Some(Event::Reply(Reply::Snapshot {
        snapshot, notice, ..
    })) = read.next().await
    else {
        panic!("expected account snapshot");
    };
    assert!(notice.is_none());
    assert_eq!(snapshot.iter().len(), 1);
    assert_eq!(snapshot.selected().unwrap().name(), "Notch");
    finish(read).await.unwrap();
}

pub(super) fn account_snapshot(fixture: &Fixture, worker: &Service<Reply>) -> AccountSnapshot {
    let mut read = fixture.account(worker, Action::Change(Change::Read));
    run(async {
        let Some(Event::Reply(Reply::Snapshot {
            snapshot,
            notice: None,
        })) = read.next().await
        else {
            panic!("expected account snapshot");
        };
        finish(&mut read).await.unwrap();
        snapshot
    })
}

struct AccountEvents(mpsc::Sender<AccountEvent>);

impl PostHook<AccountEvent> for AccountEvents {
    async fn after(
        &self,
        event: &EventEnvelope<AccountEvent>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0.send(*event.payload()).unwrap();
        Ok(())
    }
}

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn desktop_account_events_report_only_committed_changes_in_their_root() {
    let fixture = Fixture::new();
    fixture
        .images
        .configure_for_executable(fixture.source_executable.clone());
    let lifecycle = DesktopLifecycle::start();
    let events = lifecycle.events();
    let scope = AccountScope::default();
    let service = for_root(fixture.data.clone(), &events, scope);
    let (_observer, received) = observe(&events, scope);

    let (initial, notice) = run(service.change(Change::Read)).unwrap();
    assert!(notice.is_none());
    assert_eq!(
        received.recv_timeout(DEADLINE).unwrap(),
        AccountEvent::RootAvailable
    );
    let second_path = fixture.root.path().join("other user data");
    let second_scope = AccountScope::default();
    let (_other_observer, other_events) = observe(&events, second_scope);
    let other = for_root(
        DataDir::isolated(second_path).unwrap(),
        &events,
        second_scope,
    );
    let (other_root, _) = run(other.change(Change::Read)).unwrap();
    assert_eq!(
        other_events.recv_timeout(DEADLINE).unwrap(),
        AccountEvent::RootAvailable
    );

    assert_launcher_changes(
        &service,
        initial.launcher(),
        other_root.launcher(),
        &received,
    );
    assert_offline_changes(&service, initial.launcher(), &received);
    assert!(matches!(
        received.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
    assert!(matches!(
        other_events.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
    drop(service);
    drop(other);
    fixture.wait_for_cleanup();
}

fn observe(
    events: &DesktopEvents,
    scope: AccountScope,
) -> (ScopedRegistration, mpsc::Receiver<AccountEvent>) {
    let (sent, received) = mpsc::channel();
    let options = CallbackOptions::new("account-smoke", 0, DEADLINE);
    let observer = events
        .register(
            scope.event_scope(),
            Registration::post_hook(options, AccountEvents(sent)),
        )
        .unwrap()
        .unwrap();
    (observer, received)
}

fn assert_launcher_changes(
    service: &axlauncher_core::desktop::accounts::DesktopAccounts,
    initial: LauncherId,
    foreign: LauncherId,
    events: &mpsc::Receiver<AccountEvent>,
) {
    let (created, notice) = run(service.change(Change::CreateLauncher {
        name: "Fixture Launcher".to_owned(),
    }))
    .unwrap();
    assert!(notice.is_none());
    let (unchanged, failure) = run(service.change(Change::SelectLauncher(foreign))).unwrap();
    assert!(failure.is_some());
    assert_eq!(created.launcher(), unchanged.launcher());
    let (unchanged, notice) =
        run(service.change(Change::SelectLauncher(created.launcher()))).unwrap();
    assert!(notice.is_none());
    assert_eq!(created.launcher(), unchanged.launcher());
    let (changed, notice) = run(service.change(Change::SelectLauncher(initial))).unwrap();
    assert!(notice.is_none());
    assert_eq!(initial, changed.launcher());
    assert_change(events, CommittedChange::LauncherCreated(created.launcher()));
    assert_change(events, CommittedChange::LauncherSelected(initial));
}

fn assert_change(events: &mpsc::Receiver<AccountEvent>, expected: CommittedChange) {
    assert_eq!(
        events.recv_timeout(DEADLINE).unwrap(),
        AccountEvent::Changed(expected)
    );
}

fn assert_offline_changes(
    service: &axlauncher_core::desktop::accounts::DesktopAccounts,
    launcher: LauncherId,
    events: &mpsc::Receiver<AccountEvent>,
) {
    let (snapshot, notice) = run(service.change(Change::AddOffline {
        launcher,
        name: "FixturePlayer".into(),
        uuid: String::new(),
    }))
    .unwrap();
    assert!(notice.is_none());
    let key = snapshot.selected_key().unwrap();
    assert_change(events, CommittedChange::OfflineAdded(key));
    let (snapshot, notice) = run(service.change(Change::Select { launcher, id: None })).unwrap();
    assert!(notice.is_none());
    assert!(snapshot.selected().is_none());
    assert_change(
        events,
        CommittedChange::MinecraftSelected {
            launcher,
            selected: None,
        },
    );
    let (_, notice) = run(service.change(Change::Remove(key))).unwrap();
    assert!(notice.is_none());
    assert_change(events, CommittedChange::Removed(key));
}
