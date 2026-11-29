use axlauncher_core::desktop::accounts::{AccountId, LauncherAccount};
use axlauncher_core::desktop::events::DesktopLifecycle;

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

    let player = launch_player(Some(&snapshot), None, None, || {
        Session::offline("Temporary")
    });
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

#[test]
fn account_root_observes_successful_snapshots_only_for_this_session() {
    use std::sync::mpsc;
    use std::time::Duration;

    use axlauncher_core::desktop::accounts::{AccountSessionApplied, root_scope};
    use axlauncher_core::desktop::events::RootScope;
    use axlauncher_core::event::{
        CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, EventScope, PostHook,
        Registration,
    };

    struct Roots(mpsc::Sender<RootScope>);
    impl PostHook<AccountSessionApplied> for Roots {
        async fn after(
            &self,
            event: &EventEnvelope<AccountSessionApplied>,
            _: DispatchOutcome,
        ) -> Result<(), CallbackError> {
            if let AccountSessionApplied::RootChanged { root } = *event.payload() {
                self.0.send(root).unwrap();
            }
            Ok(())
        }
    }

    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let fixture = tempfile::tempdir().unwrap();
    let left = DataDir::isolated(fixture.path().join("left")).unwrap();
    let right = DataDir::isolated(fixture.path().join("right")).unwrap();
    let left_root = root_scope(&left, &events);
    let right_root = root_scope(&right, &events);
    assert_eq!(left_root, root_scope(&left, &lifecycle.events()));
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
    for (value, root, loaded) in [
        (next(), left_root, true),
        (next(), left_root, true),
        (None, right_root, true),
        (next(), right_root, false),
        (next(), right_root, true),
        (next(), left_root, true),
    ] {
        let slot = AccountRootSession::reserve_snapshot(&events).unwrap();
        accept_account_snapshot(value, &mut snapshot, &mut session, root, loaded, slot);
    }
    for root in [left_root, right_root, left_root] {
        assert_eq!(observed.recv_timeout(deadline).unwrap(), root);
    }
    assert!(observed.try_recv().is_err());
    assert!(!left.path(axlauncher_core::storage::DataPath::Root).exists());
    assert!(
        !right
            .path(axlauncher_core::storage::DataPath::Root)
            .exists()
    );
}
