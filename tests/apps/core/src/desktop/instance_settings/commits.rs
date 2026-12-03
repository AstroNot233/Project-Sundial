// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::{Barrier, mpsc};
use std::time::Duration;

use axlauncher_event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, PostHook, Registration,
};

use super::*;
use crate::desktop::{
    events::DesktopLifecycle,
    instances::{InstanceCommit, InstanceCommitted, InstanceCreation},
    java,
};

struct Commits(mpsc::Sender<InstanceCommit>);

impl PostHook<InstanceCommitted> for Commits {
    async fn after(
        &self,
        event: &EventEnvelope<InstanceCommitted>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0.send(event.payload().commit()).unwrap();
        Ok(())
    }
}

const DEADLINE: Duration = Duration::from_secs(5);

#[test]
fn concurrent_rename_checks_the_original_value_and_reports_only_the_winner() {
    let root = tempfile::tempdir().unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let data = DataDir::isolated(root.path()).unwrap();
    let instances = DesktopInstances::new(data.clone(), &events);
    let (sender, updates) = mpsc::channel();
    let _observation = events
        .register(
            instances.scope(),
            Registration::post_hook(
                CallbackOptions::new("instance-edits-test", 0, DEADLINE),
                Commits(sender),
            ),
        )
        .unwrap();
    let directory = instances
        .create("Original", profile::Game::new("1.21.11"))
        .unwrap();
    assert_eq!(
        updates.recv_timeout(DEADLINE).unwrap().change(),
        InstanceChange::Created(InstanceCreation::New)
    );
    let discovery = profile::discover(data.path(DataPath::Profiles));
    let target = InstanceTarget::new(&discovery.instances[0], &data);

    let current = concurrent_rename(&instances, &data, &target);
    let right = profile::read(&directory).unwrap().unwrap();
    commit_name(
        &instances,
        &current,
        &right.instance.name,
        &EditCancellation::default(),
    )
    .unwrap();
    check_heap_commit(&instances, &current);
    for (revision, expected) in [
        (
            2,
            InstanceChange::Renamed {
                display_name_changed: true,
                folder: None,
            },
        ),
        (3, InstanceChange::HeapChanged(MaximumHeap::new(2048))),
    ] {
        let event = updates.recv_timeout(DEADLINE).unwrap();
        assert_eq!(event.instance(), Some(current.event_id()));
        assert_eq!(event.revision(), revision);
        assert_eq!(event.change(), expected);
    }
    assert!(updates.try_recv().is_err());
}

#[test]
fn unchanged_instance_edits_publish_no_commit_and_release_capacity() {
    let root = tempfile::tempdir().unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let data = DataDir::isolated(root.path()).unwrap();
    let instances = DesktopInstances::new(data.clone(), &events);
    let (sender, updates) = mpsc::channel();
    let _observation = events
        .register(
            instances.scope(),
            Registration::post_hook(
                CallbackOptions::new("instance-unchanged-test", 0, DEADLINE),
                Commits(sender),
            ),
        )
        .unwrap();
    instances
        .create("Original", profile::Game::new("1.21.11"))
        .unwrap();
    assert_eq!(
        updates.recv_timeout(DEADLINE).unwrap().change(),
        InstanceChange::Created(InstanceCreation::New)
    );
    let discovery = profile::discover(data.path(DataPath::Profiles));
    let target = InstanceTarget::new(&discovery.instances[0], &data);
    commit_name(
        &instances,
        &target,
        &target.name,
        &EditCancellation::default(),
    )
    .unwrap();
    commit_heap(
        &instances,
        &target,
        target.heap,
        &EditCancellation::default(),
    )
    .unwrap();
    assert!(updates.try_recv().is_err());

    commit_name(&instances, &target, "Renamed", &EditCancellation::default()).unwrap();
    assert_eq!(
        updates.recv_timeout(DEADLINE).unwrap().change(),
        InstanceChange::Renamed {
            display_name_changed: true,
            folder: None,
        }
    );
}

#[test]
fn minecraft_rename_observes_the_destination_key_and_moves_the_java_choice() {
    use crate::desktop::instance_model::{InstanceRoot, discover_root};

    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let (root, game) = register_minecraft(&data, temp.path(), &lifecycle);
    write_version(&game, "Original", r#"{"id":"Original"}"#);
    let saved_root = data.path(DataPath::Root);
    let java_path = temp.path().join("java");
    state::javas::update(saved_root, |saved| {
        saved.set_minecraft_preference(root.id(), "Original", Some(java_path.clone()))
    })
    .unwrap();
    let registered = InstanceRoot::Minecraft(root.clone());
    let entry = discover_root(&data, &registered).instances.remove(0);
    let target = InstanceTarget::from_instance(&entry, &data).unwrap();
    let events = lifecycle.events();
    let (sender, updates) = mpsc::channel();
    let _observation = events
        .register(
            registered.scope(&data, &events),
            Registration::post_hook(
                CallbackOptions::new("minecraft-rename-test", 0, DEADLINE),
                Commits(sender),
            ),
        )
        .unwrap();
    target.check_scope(&data).unwrap();
    let renamed = target
        .native
        .as_ref()
        .unwrap()
        .rename(&data, &events, "New name", &EditCancellation::default())
        .unwrap();
    let commit = updates.recv_timeout(DEADLINE).unwrap();
    let entry = discover_root(&data, &registered).instances.remove(0);
    assert_eq!(renamed, entry.location().directory());
    assert_eq!(commit.instance(), Some(entry.id()));
    let java = state::javas::load(saved_root).unwrap();
    assert_eq!(java.minecraft_preference(root.id(), "Original"), None);
    assert_eq!(
        java.minecraft_preference(root.id(), "New name"),
        Some(java_path.as_path())
    );
}

#[test]
fn minecraft_deletion_clears_only_the_removed_folders_java_choice() {
    use crate::desktop::instance_model::{InstanceRoot, discover_root};

    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let (root, game) = register_minecraft(&data, temp.path(), &lifecycle);
    for (name, json) in [
        ("base", r#"{"id":"base"}"#),
        ("dependent", r#"{"id":"dependent","inheritsFrom":"base"}"#),
    ] {
        write_version(&game, name, json);
    }
    let java_path = temp.path().join("java");
    let data_root = data.path(DataPath::Root);
    state::javas::update(data_root, |saved| {
        for folder in ["base", "dependent"] {
            saved.set_minecraft_preference(root.id(), folder, Some(java_path.clone()));
        }
    })
    .unwrap();
    let entry = discover_root(&data, &InstanceRoot::Minecraft(root.clone()))
        .instances
        .remove(0);
    let target = InstanceTarget::from_instance(&entry, &data).unwrap();
    let events = lifecycle.events();
    assert!(
        target
            .delete(&data, &events)
            .unwrap_err()
            .contains("references")
    );
    assert_eq!(
        state::javas::load(data_root)
            .unwrap()
            .minecraft_preference(root.id(), "base"),
        Some(java_path.as_path())
    );

    write_version(&game, "dependent", r#"{"id":"dependent"}"#);
    target.delete(&data, &events).unwrap();
    assert!(!entry.location().directory().exists());
    let saved = state::javas::load(data_root).unwrap();
    assert_eq!(saved.minecraft_preference(root.id(), "base"), None);
    assert_eq!(
        saved.minecraft_preference(root.id(), "dependent"),
        Some(java_path.as_path())
    );
}

#[test]
fn minecraft_java_writes_refuse_a_folder_edit_and_a_deleted_instance() {
    use crate::desktop::instance_model::{InstanceRoot, discover_root};
    use axlauncher_storage::GameAccess;

    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let (root, game) = register_minecraft(&data, temp.path(), &lifecycle);
    write_version(&game, "Original", r#"{"id":"Original"}"#);
    let entry = discover_root(&data, &InstanceRoot::Minecraft(root))
        .instances
        .remove(0);
    let runtime = java::test_runtime(&temp.path().join("test-java"), 21);
    let runtime = java::add(&data, &runtime).unwrap();
    let select = || java::set_minecraft_preference(&data, &events, &entry, Some(runtime.path()));

    let edits = game.lock(GameAccess::EditVersion("Original")).unwrap();
    assert!(matches!(
        select(),
        Err(java::JavaCatalogError::InstanceLock(_))
    ));
    assert_eq!(java::list(&data).unwrap().instance_preference(&entry), None);
    drop(edits);
    select().unwrap();
    assert_eq!(
        java::list(&data).unwrap().instance_preference(&entry),
        Some(runtime.path())
    );

    InstanceTarget::from_instance(&entry, &data)
        .unwrap()
        .delete(&data, &events)
        .unwrap();
    assert!(matches!(
        select(),
        Err(java::JavaCatalogError::InstanceChanged)
    ));
    assert_eq!(java::list(&data).unwrap().instance_preference(&entry), None);
}

fn register_minecraft(
    data: &DataDir,
    parent: &Path,
    lifecycle: &DesktopLifecycle,
) -> (axlauncher_state::MinecraftRoot, axlauncher_storage::GameDir) {
    use crate::desktop::settings::DesktopSettings;
    use axlauncher_storage::{GameDir, GameLayout};

    let directory = parent.join("minecraft");
    std::fs::create_dir(&directory).unwrap();
    let settings = DesktopSettings::new(data.clone(), &lifecycle.events())
        .roots()
        .register_minecraft_root(&directory)
        .unwrap();
    let root = settings.minecraft_roots().next().unwrap().clone();
    let tree = GameDir::new(
        root.path(),
        GameLayout::Minecraft {
            launcher_cache: data.path(DataPath::Cache).to_owned(),
        },
    );
    (root, tree)
}

fn write_version(game: &axlauncher_storage::GameDir, name: &str, json: &str) {
    let document = game.version_path(name, axlauncher_storage::VersionPath::Document);
    std::fs::create_dir_all(document.parent().unwrap()).unwrap();
    std::fs::write(document, json).unwrap();
}

fn concurrent_rename(
    instances: &DesktopInstances,
    data: &DataDir,
    target: &InstanceTarget,
) -> InstanceTarget {
    let barrier = Barrier::new(2);
    let edit = |name| {
        barrier.wait();
        commit_name(instances, target, name, &EditCancellation::default())
    };
    let (left, right) = std::thread::scope(|scope| {
        let left = scope.spawn(|| edit("Left"));
        let right = edit("Right");
        (left.join().unwrap(), right)
    });
    assert_ne!(left.is_ok(), right.is_ok());
    let winner = left.as_ref().ok().or(right.as_ref().ok()).unwrap();
    let loser = left.as_ref().err().or_else(|| right.as_ref().err());
    let discovery = profile::discover(data.path(DataPath::Profiles));
    assert_eq!(
        winner.instance.name,
        discovery.instances[0].profile.instance.name
    );
    assert!(matches!(
        loser,
        Some(EditError::Instance(ProfileUpdateError::ChangedField(_)))
    ));
    InstanceTarget::new(&discovery.instances[0], data)
}

fn check_heap_commit(instances: &DesktopInstances, current: &InstanceTarget) {
    let cancelled = EditCancellation::default();
    cancelled.cancel();
    commit_heap(instances, current, None, &EditCancellation::default()).unwrap();
    assert!(matches!(
        commit_heap(instances, current, MaximumHeap::new(2048), &cancelled),
        Err(EditError::Instance(ProfileUpdateError::Cancelled))
    ));
    commit_heap(
        instances,
        current,
        MaximumHeap::new(2048),
        &EditCancellation::default(),
    )
    .unwrap();
}

#[test]
fn java_preference_observations_follow_changes_and_registration_removal() {
    let root = tempfile::tempdir().unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let data = DataDir::isolated(root.path()).unwrap();
    let instances = DesktopInstances::new(data.clone(), &events);
    let (sender, updates) = mpsc::channel();
    let _observation = events
        .register(
            instances.scope(),
            Registration::post_hook(
                CallbackOptions::new("instance-java-test", 0, DEADLINE),
                Commits(sender),
            ),
        )
        .unwrap();
    let directory = instances
        .create("Instance", profile::Game::new("1.21.11"))
        .unwrap();
    assert_eq!(
        updates.recv_timeout(DEADLINE).unwrap().change(),
        InstanceChange::Created(InstanceCreation::New)
    );
    let profile = profile::read(&directory).unwrap().unwrap();
    let runtime = java::test_runtime(&root.path().join("test-runtime"), 21);
    assert!(java::set_profile_preference(&data, &events, profile.id(), Some(&runtime)).is_err());
    let runtime = java::add(&data, &runtime).unwrap();
    for _ in 0..2 {
        java::set_profile_preference(&data, &events, profile.id(), Some(runtime.path())).unwrap();
    }
    assert!(java::remove(&data, &events, runtime.path()).unwrap());
    for expected in [
        InstanceChange::JavaPreferenceChanged { automatic: false },
        InstanceChange::JavaCatalogChanged,
    ] {
        assert_eq!(updates.recv_timeout(DEADLINE).unwrap().change(), expected);
    }
    assert!(updates.try_recv().is_err());
}
