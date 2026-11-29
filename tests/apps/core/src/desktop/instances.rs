// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::mpsc;
use std::time::Duration;

use axlauncher_event::{
    BusConfig, CallbackError, CallbackOptions, DispatchOutcome, EventBus, PostHook,
    PublishRejection, Registration,
};

use super::*;

const DEADLINE: Duration = Duration::from_secs(5);

struct Observations<E>(mpsc::Sender<E>);

impl<E: EventPayload + Copy> PostHook<E> for Observations<E> {
    async fn after(
        &self,
        event: &EventEnvelope<E>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0.send(*event.payload()).unwrap();
        Ok(())
    }
}

fn observe<E: EventPayload + Copy>(
    events: &DesktopEvents,
    scope: EventScope,
    name: &'static str,
) -> (axlauncher_event::ScopedRegistration, mpsc::Receiver<E>) {
    let (sender, received) = mpsc::channel();
    let observer = events
        .register(
            scope,
            Registration::post_hook(
                CallbackOptions::new(name, 0, DEADLINE),
                Observations(sender),
            ),
        )
        .unwrap();
    (observer, received)
}

#[tokio::test]
async fn profile_publication_and_session_selection_are_isolated_by_root() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instances = DesktopInstances::new(data.clone(), &events);
    let other = DesktopInstances::new(
        DataDir::isolated(root.path().join("other")).unwrap(),
        &events,
    );
    let (_observer, commits) = observe::<InstanceCommitted>(&events, instances.scope(), "commits");
    let (_selection, session) =
        observe::<InstanceSessionApplied>(&events, instances.selection_scope(), "selection");
    let (_other, other_commits) = observe::<InstanceCommitted>(&events, other.scope(), "foreign");
    assert_eq!(
        DesktopInstances::new(data, &events).scope(),
        instances.scope()
    );

    let game = Game::new("1.21.11");
    assert!(instances.create(" ", game.clone()).is_err());
    let first = instances.create("First", game.clone()).unwrap();
    let profile = profile::read(&first).unwrap().unwrap();
    let marker = axlauncher_storage::Document::Profile.path(&first);
    let original = std::fs::read(&marker).unwrap();
    let staged = instances.stage().unwrap();
    let folder = ProfileFolderName::new("imported").unwrap();
    let second = staged
        .publish_named(
            Profile::new("Imported", Some(game.clone())),
            "1.21.11",
            &folder,
        )
        .unwrap();
    let second = profile::read(&second).unwrap().unwrap();
    let failed = instances.stage().unwrap();
    assert!(
        failed
            .publish_named(Profile::new("Conflict", Some(game)), "1.21.11", &folder)
            .is_err()
    );

    assert!(
        instances
            .prepare_selection(None, Some("invalid"), EventOrigin::User)
            .unwrap()
            .is_none()
    );
    instances
        .prepare_selection(None, Some(profile.id()), EventOrigin::User)
        .unwrap()
        .unwrap()
        .applied();
    assert!(
        instances
            .prepare_selection(Some(profile.id()), Some(profile.id()), EventOrigin::User)
            .unwrap()
            .is_none()
    );
    let cancelled = instances
        .prepare_selection(Some(profile.id()), Some(second.id()), EventOrigin::User)
        .unwrap();
    drop(cancelled);
    instances
        .prepare_selection(Some(profile.id()), Some(second.id()), EventOrigin::User)
        .unwrap()
        .unwrap()
        .applied();
    assert_eq!(std::fs::read(marker).unwrap(), original);
    assert!(instances.delete(&first, second.id()).is_err());
    bus.shutdown().await;

    let received: Vec<_> = commits
        .try_iter()
        .map(|event| (event.instance(), event.revision(), event.change()))
        .collect();
    assert_eq!(
        received,
        [
            (
                Some(profile_id(profile.id())),
                1,
                InstanceChange::Created(InstanceCreation::New)
            ),
            (
                Some(profile_id(second.id())),
                2,
                InstanceChange::Created(InstanceCreation::Modpack)
            ),
        ]
    );
    let selected: Vec<_> = session
        .try_iter()
        .map(InstanceSessionApplied::selected)
        .collect();
    assert_eq!(
        selected,
        [
            Some(profile_id(profile.id())),
            Some(profile_id(second.id()))
        ]
    );
    assert!(other_commits.try_recv().is_err());
}

#[tokio::test]
async fn duplicate_instance_commit_envelopes_dispatch_only_once() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let scope = EventScope::Root(Uuid::new_v4());
    let (_registration, received) = observe::<InstanceCommitted>(&events, scope, "duplicates");
    let payload = InstanceCommitted {
        data_root: events.root_events(Path::new("test root")).scope(),
        instance: Some(Uuid::new_v4()),
        revision: 1,
        change: InstanceChange::JavaPreferenceChanged { automatic: true },
    };
    let event = EventEnvelope::new(scope, EventOrigin::User, payload);
    let _ = bus
        .try_publish(event.clone())
        .unwrap()
        .wait()
        .await
        .unwrap();
    assert_eq!(
        bus.try_publish(event).unwrap_err().reason(),
        PublishRejection::Duplicate
    );
    assert_eq!(received.try_iter().collect::<Vec<_>>(), [payload]);
}

#[tokio::test]
async fn reservation_timeout_cannot_create_an_instance() {
    use std::num::{NonZeroU8, NonZeroUsize};

    let limit = NonZeroUsize::MIN;
    let bus = EventBus::new(BusConfig::new(limit, limit, limit, limit, NonZeroU8::MIN)).unwrap();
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
