use std::{sync::mpsc, time::Duration};

use axlauncher_core::desktop::accounts::{
    AccountId, AccountSessionApplied, LauncherAccount, root_scope,
};
use axlauncher_core::desktop::data::DataRoot;
use axlauncher_core::desktop::events::{DesktopLifecycle, RootScope};
use axlauncher_event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, EventScope, PostHook,
    Registration,
};
use axlauncher_storage::{DataDir, Document, Layers, RunMode};

use super::view_state::account_event_matches;
use super::*;

#[test]
fn an_empty_anonymous_launcher_uses_the_temporary_player() {
    let launcher = LauncherId::new("b50ad385-829d-3141-a216-7e7d7539ba7f".parse().unwrap());
    let snapshot = AccountSnapshot::new(
        vec![LauncherAccount::new(launcher, None)],
        launcher,
        vec![],
        None,
    );

    let player = launch_player(Some(&snapshot), None, None, || "Temporary".into());
    assert!(matches!(player, Player::Offline(_)));
}

#[test]
fn a_saved_offline_player_keeps_its_launcher_scope_at_launch() {
    let launcher = LauncherId::new("ac623055-ddf7-4b0c-bf84-add27126654f".parse().unwrap());
    let id = AccountId::Offline("b50ad385-829d-3141-a216-7e7d7539ba7f".parse().unwrap());
    let snapshot = AccountSnapshot::new(
        vec![LauncherAccount::new(launcher, Some("Local".into()))],
        launcher,
        vec![Account::new(id, "Saved".into(), None, None)],
        Some(id),
    );
    let root = tempfile::tempdir().unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let service = for_root(DataDir::isolated(root.path()).unwrap(), &lifecycle.events());
    let player = launch_player(Some(&snapshot), Some(&service), None, || {
        panic!("saved identities must not silently become temporary players")
    });
    assert!(
        matches!(player, Player::Saved { key, .. } if key.launcher() == launcher && key.id() == id)
    );
}

struct Roots(mpsc::Sender<RootScope>);

impl PostHook<AccountSessionApplied> for Roots {
    async fn after(
        &self,
        event: &EventEnvelope<AccountSessionApplied>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        if let AccountSessionApplied::RootChanged { root, .. } = *event.payload() {
            self.0.send(root).unwrap();
        }
        Ok(())
    }
}

#[test]
fn account_root_observes_successful_snapshots_only_for_this_session() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let fixture = tempfile::tempdir().unwrap();
    let left = DataDir::isolated(fixture.path().join("left")).unwrap();
    let right = DataDir::isolated(fixture.path().join("right")).unwrap();
    let left_device = root_scope(left.layers().device_user(), &events);
    let left_root = root_scope(left.layers().archive(), &events);
    let right_device = root_scope(right.layers().device_user(), &events);
    let right_root = root_scope(right.layers().archive(), &events);
    let deadline = Duration::from_secs(5);
    let (sender, observed) = mpsc::channel();
    let _observer = events
        .register(
            EventScope::System,
            Registration::post_hook(
                CallbackOptions::new("applied-account-root-test", 0, deadline),
                Roots(sender),
            ),
        )
        .unwrap();
    let launcher = LauncherId::new("ac623055-ddf7-4b0c-bf84-add27126654f".parse().unwrap());
    let next = || Some(AccountSnapshot::new(vec![], launcher, vec![], None));
    let mut snapshot = None;
    let mut session = AccountRootSession::default();
    for (value, root, device, loaded) in [
        (next(), left_root, left_device, true),
        (next(), left_root, left_device, true),
        (None, right_root, right_device, true),
        (next(), right_root, right_device, false),
        (next(), right_root, right_device, true),
        (next(), left_root, left_device, true),
    ] {
        let slot = AccountRootSession::reserve_snapshot(&events).unwrap();
        accept_account_snapshot(
            value,
            &mut snapshot,
            &mut session,
            root,
            device,
            loaded,
            slot,
        );
    }
    for root in [left_root, right_root, left_root] {
        assert_eq!(observed.recv_timeout(deadline).unwrap(), root);
    }
    assert!(observed.try_recv().is_err());
    assert!(
        !Document::Launchers
            .path(left.layers().device_user())
            .exists()
    );
    assert!(
        !Document::Launchers
            .path(right.layers().device_user())
            .exists()
    );
}

#[test]
fn launcher_scope_changes_reach_a_sibling_archive_view() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let fixture = tempfile::tempdir().unwrap();
    let left = DataDir::isolated(fixture.path()).unwrap();
    let right = DataDir::from_resolved_roots(
        Layers::new(
            left.layers().global().to_owned(),
            left.layers().device_user().to_owned(),
            left.layers().archive().parent().unwrap().join("sibling"),
            None,
        ),
        RunMode::Installed,
    )
    .unwrap();
    let left = DataRoot::from(left);
    let right = DataRoot::from(right);
    assert_eq!(
        root_scope(left.device_root(), &events),
        root_scope(right.device_root(), &events)
    );
    assert_ne!(
        root_scope(left.archive_root(), &events),
        root_scope(right.archive_root(), &events)
    );
    let event = AccountSessionApplied::Snapshot {
        root: root_scope(left.archive_root(), &events),
        device: root_scope(left.device_root(), &events),
    };

    assert!(account_event_matches(event, &left, &events));
    assert!(account_event_matches(event, &right, &events));
}
