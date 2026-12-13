// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::mpsc;

use axlauncher_core::desktop::accounts::{
    AccountCommit, AccountCommitted, CommittedChange, LauncherId, SelectionChange, for_root,
    root_scope,
};
use axlauncher_core::desktop::events::{DesktopEvents, DesktopLifecycle, RootScope};
use axlauncher_event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, PostHook, Registration,
    ScopedRegistration,
};
use axlauncher_worker::accounts::{AccountSnapshot, Identity};

use super::*;

async fn assert_added(request: &mut Request<Reply>, launcher: LauncherId) {
    assert!(matches!(
        request.next().await,
        Some(Event::Reply(Reply::Saving))
    ));
    assert!(matches!(
        request.next().await,
        Some(Event::Reply(Reply::Committed(commit)))
            if matches!(commit.change(), CommittedChange::OfflineAdded(key) if key.launcher() == launcher)
    ));
    assert_account(request).await;
}

async fn assert_account(read: &mut Request<Reply>) {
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

struct AccountEvents(mpsc::Sender<AccountCommit>);

impl PostHook<AccountCommitted> for AccountEvents {
    async fn after(
        &self,
        event: &EventEnvelope<AccountCommitted>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0.send(event.payload().commit()).unwrap();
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
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let scope = root_scope(fixture.data.identity(), &events);
    let service = for_root(fixture.data.clone(), &events);
    let (_observer, received) = observe(&events, scope);

    let (initial, notice) = run(service.change(Change::Read)).unwrap();
    assert!(notice.is_none());
    let second_path = fixture.root.path().join("other user data");
    let second = DataDir::isolated(second_path).unwrap();
    let second_scope = root_scope(second.identity(), &events);
    let (_other_observer, other_events) = observe(&events, second_scope);
    let other = for_root(second, &events);
    let (other_root, _) = run(other.change(Change::Read)).unwrap();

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
    scope: RootScope,
) -> (ScopedRegistration, mpsc::Receiver<AccountCommit>) {
    let (sent, received) = mpsc::channel();
    let options = CallbackOptions::new("account-smoke", 0, DEADLINE);
    let observer = events
        .register(
            scope.event_scope(),
            Registration::post_hook(options, AccountEvents(sent)),
        )
        .unwrap();
    (observer, received)
}

fn assert_launcher_changes(
    service: &axlauncher_core::desktop::accounts::DesktopAccounts,
    initial: LauncherId,
    foreign: LauncherId,
    events: &mpsc::Receiver<AccountCommit>,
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
    assert_change(
        events,
        CommittedChange::LauncherCreated(created.launcher()),
        SelectionChange::Launcher {
            launcher: created.launcher(),
            minecraft: None,
        },
    );
    assert_change(
        events,
        CommittedChange::LauncherSelected(initial),
        SelectionChange::Launcher {
            launcher: initial,
            minecraft: None,
        },
    );
}

fn assert_change(
    events: &mpsc::Receiver<AccountCommit>,
    change: CommittedChange,
    selection: SelectionChange,
) {
    let commit = events.recv_timeout(DEADLINE).unwrap();
    let rendered = format!("{commit:?}");
    for hidden in ["token", "password", "secret", "://"] {
        assert!(!rendered.contains(hidden), "commit exposed {hidden}");
    }
    assert_eq!(commit, AccountCommit::new(change, Some(selection)));
}

fn assert_offline_changes(
    service: &axlauncher_core::desktop::accounts::DesktopAccounts,
    launcher: LauncherId,
    events: &mpsc::Receiver<AccountCommit>,
) {
    let (snapshot, notice) = run(service.change(Change::AddOffline {
        launcher,
        name: "FixturePlayer".into(),
        uuid: String::new(),
    }))
    .unwrap();
    assert!(notice.is_none());
    let key = snapshot.selected_key().unwrap();
    let selected = SelectionChange::Minecraft {
        launcher,
        selected: Some(key.id()),
    };
    let cleared = SelectionChange::Minecraft {
        launcher,
        selected: None,
    };
    assert_change(events, CommittedChange::OfflineAdded(key), selected);
    let other = LauncherId::new("8779c06c-5598-4e84-acc2-6fcadc4545be".parse().unwrap());
    let (_, failure) = run(service.change(Change::Select {
        launcher: other,
        id: Some(key.id()),
    }))
    .unwrap();
    assert!(failure.is_some());
    let (_, notice) = run(service.change(Change::Select {
        launcher,
        id: Some(key.id()),
    }))
    .unwrap();
    assert!(notice.is_none());
    let (snapshot, notice) = run(service.change(Change::Select { launcher, id: None })).unwrap();
    assert!(notice.is_none());
    assert!(snapshot.selected().is_none());
    assert_change(
        events,
        CommittedChange::MinecraftSelected {
            launcher,
            selected: None,
        },
        cleared,
    );
    let (_, notice) = run(service.change(Change::Select {
        launcher,
        id: Some(key.id()),
    }))
    .unwrap();
    assert!(notice.is_none());
    assert_change(
        events,
        CommittedChange::MinecraftSelected {
            launcher,
            selected: Some(key.id()),
        },
        selected,
    );
    assert_launcher_restores_minecraft_selection(service, key, events);
    let (_, notice) = run(service.change(Change::Remove(key))).unwrap();
    assert!(notice.is_none());
    assert_change(events, CommittedChange::Removed(key), cleared);
}

fn assert_launcher_restores_minecraft_selection(
    service: &axlauncher_core::desktop::accounts::DesktopAccounts,
    key: axlauncher_core::desktop::accounts::AccountKey,
    events: &mpsc::Receiver<AccountCommit>,
) {
    let (other, notice) = run(service.change(Change::CreateLauncher {
        name: "Other".into(),
    }))
    .unwrap();
    assert!(notice.is_none());
    assert_change(
        events,
        CommittedChange::LauncherCreated(other.launcher()),
        SelectionChange::Launcher {
            launcher: other.launcher(),
            minecraft: None,
        },
    );
    let (snapshot, notice) = run(service.change(Change::SelectLauncher(key.launcher()))).unwrap();
    assert!(notice.is_none());
    assert_eq!(snapshot.selected_key(), Some(key));
    assert_change(
        events,
        CommittedChange::LauncherSelected(key.launcher()),
        SelectionChange::Launcher {
            launcher: key.launcher(),
            minecraft: Some(key.id()),
        },
    );
}

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn one_executable_loads_accounts_and_seed_map_on_demand() {
    let fixture = Fixture::new();
    let worker = fixture.accounts();
    assert!(!fixture.has_extracted_libraries());
    let hold = worker.hold();
    let empty = account_snapshot(&fixture, &worker);
    assert!(empty.selected().is_none());
    assert_eq!(empty.launchers().len(), 1);
    assert!(empty.launchers().next().unwrap().name().is_none());
    let mut add = fixture.account(
        &worker,
        Action::Change(Change::AddOffline {
            launcher: empty.launcher(),
            name: "Notch".into(),
            uuid: String::new(),
        }),
    );
    let pid = worker.running_id().unwrap();
    run(finish(&mut add)).unwrap();
    let mut read = fixture.account(&worker, Action::Change(Change::Read));
    assert_eq!(worker.running_id(), Some(pid));
    run(assert_account(&mut read));
    let selected = account_snapshot(&fixture, &worker).selected_key().unwrap();
    let mut resolve = fixture.account(
        &worker,
        Action::Resolve {
            key: selected,
            proxy: None,
        },
    );
    run(async {
        assert!(matches!(
            resolve.next().await,
            Some(Event::Reply(Reply::Identity(Identity::Offline { name }))) if name == "Notch"
        ));
        finish(&mut resolve).await.unwrap();
    });
    drop(hold);
    fixture.wait_for_cleanup();
    assert!(worker.running_id().is_none());

    let mut read = fixture.account(&worker, Action::Change(Change::Read));
    run(assert_account(&mut read));
    fixture.wait_for_cleanup();
    super::assert_seed_map(&fixture);
}

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn account_worker_never_reuses_sessions_across_data_roots() {
    let fixture = Fixture::new();
    let worker = fixture.accounts();
    let hold = worker.hold();
    let launcher = account_snapshot(&fixture, &worker).launcher();
    let mut add = fixture.account(
        &worker,
        Action::Change(Change::AddOffline {
            launcher,
            name: "Notch".into(),
            uuid: String::new(),
        }),
    );
    run(assert_added(&mut add, launcher));

    let other = DataDir::isolated(fixture.root.path().join("other profile")).unwrap();
    let action = || Command::new(&other, Action::Change(Change::Read));
    let mut wrong_root = worker.request(&other, action()).unwrap();
    assert!(
        run(finish(&mut wrong_root))
            .unwrap_err()
            .contains("different data directory")
    );
    drop(hold);
    worker.close_and_wait();
    fixture.wait_for_cleanup();

    let worker = fixture.accounts();
    let mut read = worker.request(&other, action()).unwrap();
    run(async {
        let Some(Event::Reply(Reply::Snapshot { snapshot, .. })) = read.next().await else {
            panic!("expected a snapshot of the new data root");
        };
        assert!(snapshot.selected().is_none());
        finish(&mut read).await.unwrap();
    });
    worker.close_and_wait();
}
