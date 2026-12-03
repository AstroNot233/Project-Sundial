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
use axlauncher_core::state::profile::{self, Game};
use axlauncher_core::storage::{DataDir, DataPath};
use axlauncher_ui::{AnyWindowHandle, AppContext, Entity, Palette, WindowOptions, kit};
use gpui::{TestAppContext, VisualTestContext};

use super::*;
use crate::{Startup, load_at};

const DEADLINE: Duration = Duration::from_secs(5);

fn desktop_window(
    cx: &TestAppContext,
    data: DataDir,
    events: DesktopEvents,
) -> (AnyWindowHandle, Entity<RootView>) {
    let loaded = load_at(data.clone());
    let startup = Startup {
        palette: Palette::Dark,
        instances: crate::scan_instances(Some(&data), loaded.settings.as_ref()),
        loaded,
        events,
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
    cx.run_until_parked();
    assert_selection(&cx, &view, Some(&first));
    visual.deactivate_window();
    let second = profile::create(&profiles, "Added while inactive", Game::new("1.20.1")).unwrap();
    visual.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert!(cx.read(|cx| view.read(cx).instances.find(&second).is_some()));
    assert_selection(&cx, &view, Some(&first));
    cx.quit();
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

type Change = (EventScope, InstanceCommit);

struct Commits(mpsc::Sender<Change>);

impl PostHook<InstanceCommitted> for Commits {
    async fn after(
        &self,
        event: &EventEnvelope<InstanceCommitted>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0
            .send((event.metadata().scope, event.payload().commit()))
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
    let foreign = (foreign.scope(), recent.1);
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
                .for_each(|(scope, commit)| view.instance_committed((scope, commit, None), cx));
            assert!(view.instances.find(unrelated).is_none());
            assert!(view.instances.selected().is_none());
        })
    });
}

#[test]
fn a_registered_root_event_refreshes_its_own_rows_and_keeps_the_other_selection() {
    use axlauncher_core::desktop::settings::DesktopSettings;
    use axlauncher_core::storage::{GameDir, GameLayout, VersionPath, canonical_game_path};

    let fixture = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(fixture.path().join("data")).unwrap();
    let first = fixture.path().join("first");
    let second = fixture.path().join("second");
    let lifecycle = DesktopLifecycle::start().unwrap();
    let settings = DesktopSettings::new(data.clone(), &lifecycle.events());
    for root in [&first, &second] {
        std::fs::create_dir(root).unwrap();
        settings.roots().register_minecraft_root(root).unwrap();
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
    let workspace = DesktopInstances::new(data.clone(), &events);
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
    workspace.create("Fixture", Game::new("1.21.11")).unwrap();
    let (_, commit) = received.recv_timeout(DEADLINE).unwrap();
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
            let scope = view.root_for(right).scope(&data, &events);
            view.instance_committed((scope, commit, None), cx);
            assert_eq!(view.selected_instance_id(), Some(left_id));
            assert!(view.instances.find(&refreshed).is_some());
            assert!(view.instances.find(&missed).is_none());
        })
    });
    cx.quit();
}

fn assert_selection(cx: &TestAppContext, view: &Entity<RootView>, directory: Option<&Path>) {
    let selected = cx.read(|cx| view.read(cx).selected_instance_id());
    assert_eq!(
        selected,
        directory.and_then(|directory| InstanceId::from_profile(id(directory)))
    );
}

#[test]
fn failed_native_repairs_settle_the_registered_root_slot() {
    use crate::installations::Installation;
    use axlauncher_core::desktop::installation::{InstallState, InstallTarget};
    use axlauncher_core::storage::{GameAccess, GameDir, GameLayout, VersionPath};

    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
    let root = temp.path().join("native");
    std::fs::create_dir(&root).unwrap();
    use axlauncher_core::desktop::settings::DesktopSettings;
    let lifecycle = DesktopLifecycle::start().unwrap();
    let settings = DesktopSettings::new(data.clone(), &lifecycle.events())
        .roots()
        .register_minecraft_root(&root)
        .unwrap();
    let tree = GameDir::new(
        settings.minecraft_roots().next().unwrap().path(),
        GameLayout::Minecraft {
            launcher_cache: data.path(DataPath::Cache).to_owned(),
        },
    );
    let document = tree.version_path("fixture", VersionPath::Document);
    let directory = document.parent().unwrap();
    std::fs::create_dir_all(directory).unwrap();
    std::fs::write(&document, br#"{"id":"fixture","clientVersion":"1.21.11"}"#).unwrap();
    let _lock = tree.lock(GameAccess::Install).unwrap();
    let cx = TestAppContext::single();
    let view = desktop(&cx, data.clone(), lifecycle.events());
    let key = cx.update(|cx| {
        view.update(cx, |view, cx| {
            let key = view
                .instances
                .find(directory)
                .and_then(InstallTarget::for_instance)
                .unwrap()
                .key();
            view.repair_instance(directory, cx);
            assert!(matches!(
                &view.installations[tree.root()][&key],
                Installation::Running(InstallState::Preparing)
            ));
            key
        })
    });
    wait_for_failed_repair(&cx, &view, tree.root(), &key);
    cx.read(|cx| assert!(!view.read(cx).installations.contains_key(data.game().root())));
    cx.quit();
}

fn wait_for_failed_repair(cx: &TestAppContext, view: &Entity<RootView>, root: &Path, key: &str) {
    use crate::installations::Installation;

    let deadline = std::time::Instant::now() + DEADLINE;
    loop {
        cx.run_until_parked();
        let settled = cx.read(|cx| {
            matches!(
                view.read(cx).installations[root][key],
                Installation::Failed(_)
            )
        });
        if settled {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "native repair did not settle its slot"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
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
        if event.1.change() == InstanceChange::Removed(removal) {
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
            view.instances
                .refresh_root(&paths, &InstanceRoot::Workspace);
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
