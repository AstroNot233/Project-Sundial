// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::{Mutex, mpsc};
use std::time::Duration;

use axlauncher_event::{
    BusConfig, CallbackError, CallbackOptions, DispatchOutcome, EventBus, EventEnvelope,
    EventOrigin, EventPayload, PostHook, PublishRejection, Registration,
};

use super::*;
use crate::desktop::events::publish_reserved;
use crate::desktop::instance_model::InstanceKey;
use std::num::NonZeroU64;
use uuid::Uuid;

const DEADLINE: Duration = Duration::from_secs(5);

struct Observations<E, M>(mpsc::Sender<M>, fn(&EventEnvelope<E>) -> M);

impl<E: EventPayload, M: Send + 'static> PostHook<E> for Observations<E, M> {
    async fn after(
        &self,
        event: &EventEnvelope<E>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0.send((self.1)(event)).unwrap();
        Ok(())
    }
}

fn observe<E: EventPayload, M: Send + 'static>(
    events: &DesktopEvents,
    scope: EventScope,
    name: &'static str,
    project: fn(&EventEnvelope<E>) -> M,
) -> (axlauncher_event::ScopedRegistration, mpsc::Receiver<M>) {
    let (sender, received) = mpsc::channel();
    let observer = events
        .register(
            scope,
            Registration::post_hook(
                CallbackOptions::new(name, 0, DEADLINE),
                Observations(sender, project),
            ),
        )
        .unwrap();
    (observer, received)
}

fn versioned_commit(event: &EventEnvelope<InstanceCommitted>) -> (u64, InstanceCommit) {
    (
        event.metadata().state_version.unwrap().get(),
        event.payload().commit(),
    )
}

#[test]
fn instance_commands_deliver_one_scoped_terminal_for_success_and_failure() {
    let lifecycle = crate::desktop::events::DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let temporary = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temporary.path()).unwrap();
    let instances = DesktopInstances::new(data, &events);
    let other = DesktopInstances::new(
        DataDir::isolated(temporary.path().join("other")).unwrap(),
        &events,
    );
    let terminal = |event: &EventEnvelope<InstanceRequestSettled>| event.payload().succeeded();
    let (_observe, settled) = observe(&events, instances.scope(), "instance-terminal", terminal);
    let (_other, foreign) = observe(&events, other.scope(), "foreign-terminal", terminal);
    let (_commits, commits) = observe(
        &events,
        instances.scope(),
        "versioned-commit",
        versioned_commit,
    );
    let created = futures::executor::block_on(
        instances.submit_create("New instance".into(), Game::new("1.21.11")),
    )
    .unwrap();
    assert!(created.is_dir());
    assert_eq!(settled.try_recv(), Ok(true));
    assert_eq!(commits.try_recv().unwrap().0, 1);

    let failure =
        futures::executor::block_on(instances.submit_create(String::new(), Game::new("1.21.11")));
    assert!(failure.is_err());
    assert_eq!(settled.try_recv(), Ok(false));
    assert!(settled.try_recv().is_err());
    assert!(foreign.try_recv().is_err());
    assert!(commits.try_recv().is_err());
}

#[tokio::test]
async fn profile_publication_and_session_selection_are_isolated_by_root() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instances = DesktopInstances::new(data.clone(), &events);
    let profile_path_as_data_root = events.root_events(data.path(DataPath::Profiles)).scope();
    assert_ne!(instances.scope(), profile_path_as_data_root.event_scope());
    let other = DesktopInstances::new(
        DataDir::isolated(root.path().join("other")).unwrap(),
        &events,
    );
    let (_observer, commits) = observe(&events, instances.scope(), "commits", versioned_commit);
    let (_selection, session) = observe(
        &events,
        instances.scope(),
        "selection",
        |event: &EventEnvelope<InstanceSessionApplied>| {
            assert_eq!(event.metadata().state_version, None);
            *event.payload()
        },
    );
    let (_other, other_commits) = observe(&events, other.scope(), "foreign", versioned_commit);
    assert_eq!(
        DesktopInstances::new(data.clone(), &events).scope(),
        instances.scope()
    );
    let (first, original) = create_profiles(&instances);
    let profile = profile::read(&first).unwrap().unwrap();
    let marker = axlauncher_storage::DirectoryDocument::Profile.path(&first);
    let bytes = std::fs::read(&marker).unwrap();
    apply_selections(
        &data,
        &events,
        profile_id(profile.id()),
        profile_id(original.id()),
    );
    assert_eq!(std::fs::read(marker).unwrap(), bytes);
    assert!(instances.delete(&first, original.id()).is_err());
    bus.shutdown().await;
    assert_observations(
        &commits,
        &session,
        profile_id(profile.id()),
        profile_id(original.id()),
    );
    assert!(other_commits.try_recv().is_err());
}

fn create_profiles(instances: &DesktopInstances) -> (PathBuf, Profile) {
    let game = Game::new("1.21.11");
    assert!(instances.create(" ", game.clone()).is_err());
    let first = instances.create("First", game.clone()).unwrap();
    let staged = StagedProfile::new(instances.data.path(DataPath::Profiles)).unwrap();
    let folder = ProfileFolderName::new("imported").unwrap();
    let second = instances
        .publish_staged(
            &staged,
            Profile::new("Imported", Some(game.clone())),
            "1.21.11",
            &folder,
            None,
            None,
        )
        .unwrap();
    let failed = StagedProfile::new(instances.data.path(DataPath::Profiles)).unwrap();
    assert!(
        instances
            .publish_staged(
                &failed,
                Profile::new("Conflict", Some(game)),
                "1.21.11",
                &folder,
                None,
                None,
            )
            .is_err()
    );
    (first, profile::read(&second).unwrap().unwrap())
}

fn apply_selections(data: &DataDir, events: &DesktopEvents, first: InstanceId, second: InstanceId) {
    let prepare = |previous, selected| {
        InstanceRoot::Workspace
            .prepare_selection(
                &data.clone().into(),
                events,
                previous,
                Some(selected),
                EventOrigin::User,
            )
            .unwrap()
    };
    prepare(None, first).unwrap().applied();
    assert!(prepare(Some(first), first).is_none());
    drop(prepare(Some(first), second));
    prepare(Some(first), second).unwrap().applied();
}

fn assert_observations(
    commits: &mpsc::Receiver<(u64, InstanceCommit)>,
    session: &mpsc::Receiver<InstanceSessionApplied>,
    first: InstanceId,
    second: InstanceId,
) {
    let received: Vec<_> = commits
        .try_iter()
        .map(|(version, event)| (event.instance(), version, event.change()))
        .collect();
    assert_eq!(
        received,
        [
            (
                Some(first),
                1,
                InstanceChange::Created(InstanceCreation::New)
            ),
            (
                Some(second),
                2,
                InstanceChange::Created(InstanceCreation::Modpack)
            ),
        ]
    );
    let selected: Vec<_> = session
        .try_iter()
        .map(InstanceSessionApplied::selected)
        .collect();
    assert_eq!(selected, [Some(first), Some(second)]);
}

#[tokio::test]
async fn duplicate_instance_commit_envelopes_dispatch_only_once() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let scope = EventScope::Root(Uuid::new_v4());
    let (_registration, received) = observe(&events, scope, "duplicates", versioned_commit);
    let commit = InstanceCommit {
        data_root: events.root_events(Path::new("test root")).scope(),
        instance: Some(InstanceKey::Profile(Uuid::new_v4()).id()),
        change: InstanceChange::JavaPreferenceChanged { automatic: true },
    };
    let slot = events.try_reserve(scope).unwrap();
    let envelope = || {
        slot.envelope(
            EventOrigin::User,
            InstanceCommitted {
                commit,
                selection: Arc::default(),
                update: None,
            },
            None,
        )
        .with_state_version(NonZeroU64::MIN)
    };
    let first = envelope();
    let duplicate = envelope();
    let _ = publish_reserved(slot, first).wait().await.unwrap();
    assert_eq!(
        bus.try_publish(duplicate).unwrap_err().reason(),
        PublishRejection::Duplicate
    );
    assert_eq!(received.try_iter().collect::<Vec<_>>(), [(1, commit)]);
}

#[tokio::test]
async fn reservation_timeout_cannot_create_an_instance() {
    use std::num::{NonZeroU8, NonZeroUsize};

    let limit = NonZeroUsize::MIN;
    let slots = NonZeroUsize::new(2).unwrap();
    let bus = EventBus::new(BusConfig::new(limit, slots, limit, limit, NonZeroU8::MIN)).unwrap();
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let instances = DesktopInstances::new(data.clone(), &events);
    let slot = bus.reserve(instances.scope(), Duration::ZERO).unwrap();
    let result = instances.create("No capacity", Game::new("1.21.11"));
    assert!(matches!(
        result,
        Err(InstanceWriteError::Admission(ReserveError::TimedOut))
    ));
    assert!(!data.path(DataPath::Profiles).exists());
    drop(slot);
    assert!(
        instances
            .create("Available", Game::new("1.21.11"))
            .unwrap()
            .exists()
    );
    bus.shutdown().await;
}

struct SelectionProjection(Mutex<Option<tokio::sync::oneshot::Sender<InstanceSelectionSlot>>>);

impl PostHook<InstanceCommitted> for SelectionProjection {
    async fn after(
        &self,
        event: &EventEnvelope<InstanceCommitted>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        let slot = event.payload().take_selection_slot().unwrap();
        assert!(self.0.lock().unwrap().take().unwrap().send(slot).is_ok());
        Ok(())
    }
}

#[tokio::test]
async fn committed_profile_transfers_selection_capacity_through_shutdown() {
    use std::num::{NonZeroU8, NonZeroUsize};

    let limit = NonZeroUsize::MIN;
    let slots = NonZeroUsize::new(2).unwrap();
    let bus = EventBus::new(BusConfig::new(limit, slots, slots, slots, NonZeroU8::MIN)).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let root = tempfile::tempdir().unwrap();
    let instances = DesktopInstances::new(DataDir::isolated(root.path()).unwrap(), &events);
    let scope = instances.scope();
    let (sender, slot) = tokio::sync::oneshot::channel();
    let _observer = events
        .register(
            scope,
            Registration::post_hook(
                CallbackOptions::new("profile-projection", 0, DEADLINE),
                SelectionProjection(Mutex::new(Some(sender))),
            ),
        )
        .unwrap();
    let (_selected, session) = observe(
        &events,
        scope,
        "projected-selection",
        |event: &EventEnvelope<InstanceSessionApplied>| *event.payload(),
    );
    let directory = instances.create("Selected", Game::new("1.21.11")).unwrap();
    let id = directory.file_name().unwrap().to_str().unwrap();
    assert!(matches!(
        bus.reserve(scope, Duration::ZERO),
        Err(ReserveError::TimedOut)
    ));
    bus.close();
    let slot = tokio::time::timeout(DEADLINE, slot).await.unwrap().unwrap();
    assert!(slot.applied(None, Some(profile_id(id)), EventOrigin::User));
    bus.shutdown().await;
    assert_eq!(session.try_recv().unwrap().selected(), Some(profile_id(id)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rename_commit_exposes_only_opaque_folder_identity() {
    use std::num::{NonZeroU8, NonZeroUsize};

    let limit = NonZeroUsize::new(2).unwrap();
    let bus = EventBus::new(BusConfig::new(limit, limit, limit, limit, NonZeroU8::MIN)).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instances = DesktopInstances::new(data.clone(), &events);
    let profiles = data.path(DataPath::Profiles);
    let source = profiles.join("SecretSourceName");
    let destination = profiles.join("SecretDestinationName");
    std::fs::create_dir_all(&source).unwrap();
    let (_registration, commits) = observe(
        &events,
        instances.scope(),
        "opaque-folders",
        |event: &EventEnvelope<InstanceCommitted>| event.payload().commit(),
    );
    let moved = InstanceFolderMove::new(&source, &destination);
    assert!(moved.moved_from(&source));
    assert!(moved.moved_to(&destination));
    assert!(!moved.moved_from(&destination));
    instances
        .begin_change(CommitSelection::MayChange)
        .unwrap()
        .publish(
            Some(InstanceKey::Profile(Uuid::new_v4()).id()),
            InstanceChange::Renamed {
                display_name_changed: true,
                folder: Some(moved),
            },
        );
    let commit = commits.recv_timeout(DEADLINE).unwrap();
    assert!(matches!(
        commit.change(),
        InstanceChange::Renamed {
            folder: Some(_),
            ..
        }
    ));
    let rendered = format!("{commit:?}");
    for hidden in [
        "SecretSourceName",
        "SecretDestinationName",
        root.path().to_str().unwrap(),
    ] {
        assert!(!rendered.contains(hidden), "commit exposed {hidden}");
    }
    bus.shutdown().await;
}
