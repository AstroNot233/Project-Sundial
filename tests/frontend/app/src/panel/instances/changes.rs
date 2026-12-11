// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

use axlauncher_core::desktop::{
    events::{DesktopEvents, DesktopLifecycle},
    instances::DesktopInstances,
};
use axlauncher_event::{
    CallbackError, CallbackOptions, DeliveryAttempt, DispatchOutcome, EventEnvelope, EventHandler,
    HandlerOutcome, PostHook, Registration,
};
use axlauncher_state::profile::{self, Game};
use axlauncher_storage::{DataDir, DataPath};
use axlauncher_ui::{AnyWindowHandle, AppContext, Entity, Palette, WindowOptions, kit};
use gpui::{TestAppContext, VisualTestContext};

use super::*;
use crate::Startup;

const DEADLINE: Duration = Duration::from_secs(5);

fn desktop_window(
    cx: &TestAppContext,
    data: DataDir,
    events: DesktopEvents,
) -> (AnyWindowHandle, Entity<RootView>) {
    let (loaded, settings) =
        axlauncher_core::desktop::bootstrap::load_startup_with_events(data.clone(), &events);
    let startup = Startup {
        palette: Palette::Dark,
        instances: crate::scan_instances(Some(&data), loaded.settings.as_ref()),
        loaded,
        events: events.clone(),
        settings,
        modpacks: axlauncher_core::desktop::bootstrap::modpack_client(&events),
        content: axlauncher_core::desktop::bootstrap::content_client(&events),
    };
    cx.update(|cx| {
        Palette::Dark.install(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| RootView::new(startup, window, cx))
        })
        .unwrap()
    })
}

fn desktop(cx: &TestAppContext, data: DataDir, events: DesktopEvents) -> Entity<RootView> {
    desktop_window(cx, data, events).1
}

#[test]
fn profile_creation_failure_reaches_the_normal_page_feedback() {
    let fixture = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(fixture.path()).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let app = TestAppContext::single();
    let view = desktop(&app, data, lifecycle.events());
    app.update(|cx| {
        view.update(cx, |view, cx| {
            view.show_creation("Fixture", Err("Profile could not be created".into()), cx);
            assert_eq!(
                view.operation_feedback,
                Some(Err("Profile could not be created".into()))
            );
        });
    });
    app.run_until_parked();
    app.quit();
}

#[test]
fn entering_instances_and_reactivating_the_window_discover_external_profiles() {
    use crate::panel::shell::Page;

    let fixture = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(fixture.path()).unwrap();
    let profiles = data.path(DataPath::Profiles).to_path_buf();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let cx = TestAppContext::single();
    let (window, view) = desktop_window(&cx, data, lifecycle.events());
    let mut visual = VisualTestContext::from_window(window, &cx);
    visual.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let first = profile::create(&profiles, "External", Game::new("1.20.1")).unwrap();
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert!(view.instances.find(&first).is_none());
            view.navigate(Page::Instances, window, cx);
        });
    });
    wait_for_instance(&cx, &view, &first);
    assert_selection(&cx, &view, Some(&first));
    visual.deactivate_window();
    let second = profile::create(&profiles, "Added while inactive", Game::new("1.20.1")).unwrap();
    visual.update(|window, _| window.activate_window());
    wait_for_instance(&cx, &view, &second);
    assert_selection(&cx, &view, Some(&first));
    cx.quit();
}

fn wait_for_instance(cx: &TestAppContext, view: &Entity<RootView>, directory: &Path) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        cx.run_until_parked();
        if cx.read(|cx| view.read(cx).instances.find(directory).is_some()) {
            return;
        }
        assert!(Instant::now() < deadline, "instance was not discovered");
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct RetryRemoval;

impl EventHandler<InstanceCommitted> for RetryRemoval {
    async fn handle(
        &self,
        event: &EventEnvelope<InstanceCommitted>,
        attempt: DeliveryAttempt,
    ) -> Result<HandlerOutcome, CallbackError> {
        if matches!(
            event.payload().commit().change(),
            InstanceChange::Removed(_)
        ) && attempt.number.get() == 1
        {
            return Err(CallbackError::Retryable);
        }
        Ok(HandlerOutcome::Continue)
    }
}

type Change = (EventScope, NonZeroU64, InstanceCommit);

struct Commits(mpsc::Sender<Change>);

impl PostHook<InstanceCommitted> for Commits {
    async fn after(
        &self,
        event: &EventEnvelope<InstanceCommitted>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0
            .send((
                event.metadata().scope,
                event.metadata().state_version.unwrap(),
                event.payload().commit(),
            ))
            .unwrap();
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
    let first = create(&instances, "First");
    let last = create(&instances, "Second");
    let foreign = DesktopInstances::new(
        DataDir::isolated(root.path().join("foreign")).unwrap(),
        &events,
    );
    let foreign_profile = create(&foreign, "Other");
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
    let unrelated = create(&instances, "Unrelated");
    let foreign = (foreign.scope(), NonZeroU64::MAX, recent.2);
    assert_ignores_deliveries(&cx, &view, &unrelated, [recent, old, foreign]);
    cx.quit();
}

fn assert_ignores_deliveries(
    cx: &TestAppContext,
    view: &Entity<RootView>,
    unrelated: &Path,
    deliveries: [Change; 3],
) {
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            // A second discovery would load the unrelated profile from disk.
            deliveries
                .into_iter()
                .map(|(scope, version, commit)| (scope, version, commit, None, None))
                .for_each(|delivery| view.instance_committed(delivery, cx));
            assert!(view.instances.find(unrelated).is_none());
            assert!(view.instances.selected().is_none());
        })
    });
}

#[test]
fn a_registered_root_event_refreshes_its_own_rows_and_keeps_the_other_selection() {
    use axlauncher_storage::{GameDir, GameLayout, VersionPath, canonical_game_path};

    let fixture = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(fixture.path().join("data")).unwrap();
    let first = fixture.path().join("first");
    let second = fixture.path().join("second");
    let lifecycle = DesktopLifecycle::start().unwrap();
    for root in [&first, &second] {
        std::fs::create_dir(root).unwrap();
        register_minecraft(&data, &lifecycle.events(), root.to_path_buf());
    }
    let put = |root: &Path, name: &str| {
        let tree = GameDir::new(
            root,
            GameLayout::Minecraft {
                launcher_cache: data.path(DataPath::Cache).to_path_buf(),
            },
        );
        let document = tree.version_path(name, VersionPath::Document);
        std::fs::create_dir_all(document.parent().unwrap()).unwrap();
        std::fs::write(&document, format!(r#"{{"id":"{name}"}}"#)).unwrap();
        canonical_game_path(document.parent().unwrap()).unwrap()
    };
    let left = put(&first, "same");
    let right = put(&second, "same");
    let events = lifecycle.events();
    let (_, version, commit) = workspace_commit(&data, &events);
    let cx = TestAppContext::single();
    let view = desktop(&cx, data.clone(), events.clone());
    cx.run_until_parked();
    let missed = put(&first, "left-new");
    let refreshed = put(&second, "right-new");
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            assert!(view.instances.select(&left));
            let right = view.instances.find(&right).unwrap();
            let left_id = view.selected_instance_id().unwrap();
            assert_ne!(left_id, right.id());
            let root = view.root_for(right);
            let scope = root.scope(&data.clone().into(), &events);
            let discovery =
                axlauncher_core::desktop::instance_discovery::discover_root(&data, &root);
            view.instance_committed(
                (
                    scope,
                    version,
                    commit,
                    None,
                    Some(axlauncher_core::desktop::instances::RootUpdate::Rescanned(
                        std::sync::Arc::new(discovery),
                    )),
                ),
                cx,
            );
            assert_eq!(view.selected_instance_id(), Some(left_id));
            assert!(view.instances.find(&refreshed).is_some());
            assert!(view.instances.find(&missed).is_none());
        })
    });
    cx.quit();
}

fn workspace_commit(data: &DataDir, events: &DesktopEvents) -> Change {
    let workspace = DesktopInstances::new(data.clone(), events);
    let (sent, received) = mpsc::channel();
    let _observe = events
        .register(
            workspace.scope(),
            Registration::post_hook(
                CallbackOptions::new("root-commit", 0, DEADLINE),
                Commits(sent),
            ),
        )
        .unwrap();
    create(&workspace, "Fixture");
    received.recv_timeout(DEADLINE).unwrap()
}

fn create(instances: &DesktopInstances, name: &str) -> std::path::PathBuf {
    futures::executor::block_on(instances.submit_create(name.into(), Game::new("1.21.11"))).unwrap()
}

fn register_minecraft(
    data: &DataDir,
    events: &DesktopEvents,
    root: std::path::PathBuf,
) -> axlauncher_core::desktop::settings::SettingsSnapshot {
    use axlauncher_core::desktop::{
        bootstrap::load_startup_with_events, settings::SettingsRequest,
    };
    let (_, client) = load_startup_with_events(data.clone(), events);
    futures::executor::block_on(
        client
            .unwrap()
            .submit(SettingsRequest::AddMinecraftRoot(root)),
    )
    .unwrap()
    .unwrap()
    .payload()
    .snapshot()
    .clone()
}

fn assert_selection(cx: &TestAppContext, view: &Entity<RootView>, directory: Option<&Path>) {
    let selected = cx.read(|cx| view.read(cx).selected_instance_id());
    assert_eq!(
        selected,
        directory.and_then(|directory| InstanceId::from_profile(id(directory)))
    );
}

#[path = "changes/repair.rs"]
mod repair;

#[test]
fn only_a_version_gap_counts_as_a_missed_commit() {
    let version = |value| NonZeroU64::new(value).unwrap();
    assert!(!super::skips_a_commit(None, version(1)));
    assert!(super::skips_a_commit(None, version(2)));
    assert!(!super::skips_a_commit(Some(version(4)), version(5)));
    assert!(super::skips_a_commit(Some(version(4)), version(7)));
}

#[test]
fn selection_cannot_acknowledge_a_missed_commit_but_a_scan_can() {
    let mut binding = super::InstanceSubscriptions {
        root: InstanceRoot::Workspace,
        selected_after: None,
        last_commit: NonZeroU64::new(1),
        last_scan: None,
        _subscriptions: crate::event_subscriptions::PanelSubscriptions::new(EventScope::System),
    };
    binding.record_selection(NonZeroU64::new(2));
    assert!(binding.missed_before(NonZeroU64::new(3).unwrap()));
    binding.record_scan(NonZeroU64::new(2));
    assert!(!binding.missed_before(NonZeroU64::new(3).unwrap()));
    binding.record_scan(NonZeroU64::new(1));
    assert_eq!(binding.seen(), NonZeroU64::new(2));
}

fn id(directory: &Path) -> &str {
    directory.file_name().unwrap().to_str().unwrap()
}

fn remove(
    instances: &DesktopInstances,
    directory: &Path,
    received: &mpsc::Receiver<Change>,
) -> Change {
    let removal = instances.delete(directory, id(directory)).unwrap();
    loop {
        let event = received.recv_timeout(DEADLINE).unwrap();
        if event.2.change() == InstanceChange::Removed(removal.into()) {
            return event;
        }
    }
}

#[test]
fn a_folder_move_keeps_the_selected_row_when_a_sibling_shares_its_uuid() {
    let root = tempfile::tempdir().unwrap();
    let paths = DataDir::isolated(root.path()).unwrap();
    let profiles = paths.path(DataPath::Profiles);
    let source = profile::create(profiles, "First", Game::new("1.21.11")).unwrap();
    let duplicate = profiles.join("duplicate");
    let mut copied = profile::read(&source).unwrap().unwrap();
    std::fs::create_dir(&duplicate).unwrap();
    copied.instance.name = "A duplicate".into();
    profile::save(&duplicate, &copied).unwrap();
    let destination = profiles.join("renamed");
    let lifecycle = DesktopLifecycle::start().unwrap();
    let cx = TestAppContext::single();
    let view = desktop(&cx, paths.clone(), lifecycle.events());
    cx.update(|cx| {
        view.update(cx, |view, _| {
            assert!(view.instances.select(&source));
            std::fs::rename(&source, &destination).unwrap();
            let root = InstanceRoot::Workspace;
            view.instances.replace_root(
                &root,
                axlauncher_core::desktop::instance_discovery::discover_root(&paths, &root),
            );
            assert_eq!(
                view.instances.selected().unwrap().location().directory(),
                duplicate
            );
            select_moved(view, InstanceId::from_profile(copied.id()), &destination);
            assert_eq!(
                view.instances.selected().unwrap().location().directory(),
                destination
            );
        })
    });
    cx.run_until_parked();
    cx.quit();
}

fn select_moved(view: &mut RootView, id: Option<InstanceId>, destination: &std::path::Path) {
    view.select_moved(id, |path| path == destination);
}
