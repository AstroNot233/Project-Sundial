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

struct Commits(mpsc::Sender<(u64, InstanceCommit)>);

impl PostHook<InstanceCommitted> for Commits {
    async fn after(
        &self,
        event: &EventEnvelope<InstanceCommitted>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        let version = event.metadata().state_version.unwrap().get();
        self.0.send((version, event.payload().commit())).unwrap();
        Ok(())
    }
}

const DEADLINE: Duration = Duration::from_secs(5);

fn create_profile(instances: &DesktopInstances, name: &str) -> PathBuf {
    futures::executor::block_on(instances.submit_create(name.into(), profile::Game::new("1.21.11")))
        .unwrap()
}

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
    let directory = create_profile(&instances, "Original");
    assert_eq!(
        updates.recv_timeout(DEADLINE).unwrap().1.change(),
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
    for (expected_version, expected) in [
        (
            2,
            InstanceChange::Renamed {
                display_name_changed: true,
                folder: None,
            },
        ),
        (3, InstanceChange::HeapChanged(MaximumHeap::new(2048))),
    ] {
        let (version, event) = updates.recv_timeout(DEADLINE).unwrap();
        assert_eq!(event.instance(), Some(current.event_id()));
        assert_eq!(version, expected_version);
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
    create_profile(&instances, "Original");
    assert_eq!(
        updates.recv_timeout(DEADLINE).unwrap().1.change(),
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
        updates.recv_timeout(DEADLINE).unwrap().1.change(),
        InstanceChange::Renamed {
            display_name_changed: true,
            folder: None,
        }
    );
}

#[path = "commits/native.rs"]
mod native;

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
    let directory = create_profile(&instances, "Instance");
    assert_eq!(
        updates.recv_timeout(DEADLINE).unwrap().1.change(),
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
        assert_eq!(updates.recv_timeout(DEADLINE).unwrap().1.change(), expected);
    }
    assert!(updates.try_recv().is_err());
}

struct Updates(mpsc::Sender<Option<crate::desktop::instances::RootUpdate>>);

impl PostHook<InstanceCommitted> for Updates {
    async fn after(
        &self,
        event: &EventEnvelope<InstanceCommitted>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0.send(event.payload().update()).unwrap();
        Ok(())
    }
}

#[test]
fn an_in_place_rename_patches_only_its_row_and_leaves_external_changes_detectable() {
    use crate::desktop::instance_discovery::{discover_changed_root, discover_root};
    use crate::desktop::instance_model::InstanceRoot;
    use crate::desktop::instances::RootUpdate;

    let root = tempfile::tempdir().unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let data = DataDir::isolated(root.path()).unwrap();
    let instances = DesktopInstances::new(data.clone(), &events);
    let other = create_profile(&instances, "Other");
    let directory = create_profile(&instances, "Original");
    let before = discover_root(&data, &InstanceRoot::Workspace);
    let previous_scan = before.directory_snapshot().clone();
    let other_profile = axlauncher_storage::DirectoryDocument::Profile.path(&other);
    let edited = std::fs::read_to_string(&other_profile)
        .unwrap()
        .replace("Other", "External edit");
    std::fs::write(other_profile, edited).unwrap();
    let (sender, updates) = mpsc::channel();
    let _observation = events
        .register(
            instances.scope(),
            Registration::post_hook(
                CallbackOptions::new("instance-updates-test", 0, DEADLINE),
                Updates(sender),
            ),
        )
        .unwrap();
    let target = InstanceTarget::new(
        &profile::discover(data.path(DataPath::Profiles))
            .instances
            .into_iter()
            .find(|entry| entry.directory == directory)
            .unwrap(),
        &data,
    );
    commit_name(&instances, &target, "Renamed", &EditCancellation::default()).unwrap();
    let Some(RootUpdate::Entry { instance, stamp }) = updates.recv_timeout(DEADLINE).unwrap()
    else {
        panic!("an in-place rename must publish one entry");
    };
    assert_eq!(instance.location().directory(), directory);
    assert_eq!(instance.name(), "Renamed");
    let mut patched = before;
    patched.apply_entry(std::sync::Arc::unwrap_or_clone(instance), stamp);
    assert!(!patched.directory_snapshot().same_scan(&previous_scan));
    let names: Vec<_> = patched.instances.iter().map(Instance::name).collect();
    assert_eq!(names, ["Other", "Renamed"]);
    let refreshed = discover_changed_root(
        &data,
        &InstanceRoot::Workspace,
        patched.directory_snapshot(),
    )
    .unwrap();
    let names: Vec<_> = refreshed.instances.iter().map(Instance::name).collect();
    assert_eq!(names, ["External edit", "Renamed"]);
}
