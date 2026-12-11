use std::num::{NonZeroU16, NonZeroU64};
use std::time::Duration;

use axlauncher_event::{
    CallbackOptions, EventCategory, EventEnvelope, EventOrigin, EventPayload, LifecyclePhase,
};
use axlauncher_scheduler_backend::{Reply, SchedulerError};

use crate::desktop::data::DataRoot;
use crate::desktop::events::DesktopEvents;
use crate::desktop::instance_discovery::discover_changed_root;
use crate::desktop::instance_model::{
    Instance, InstanceDirectorySnapshot, InstanceDiscovery, InstanceRoot,
};
use crate::desktop::instance_pipeline::{InstanceCommandError, edit_error, submit};

const DIRECTORY_READ: CallbackOptions =
    CallbackOptions::new("instance-directory-read", 0, Duration::from_secs(30));

pub fn open_folder(
    events: &DesktopEvents,
    data: DataRoot,
    instance: Instance,
) -> Reply<(), InstanceCommandError> {
    let tree = instance
        .location()
        .registered_root()
        .map_or(InstanceRoot::Workspace, |root| {
            InstanceRoot::Minecraft(root.clone())
        });
    submit(events, tree.scope(&data, events), move || {
        instance.reveal_folder(&data).map_err(edit_error)
    })
}

#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct InstanceReadError(#[from] SchedulerError);

#[derive(Clone)]
struct DirectoryRead<T>(T);

impl<T: Send + Sync + 'static> EventPayload for DirectoryRead<T> {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

#[derive(Clone)]
pub struct DirectoryCheck(Vec<(InstanceRoot, InstanceDirectorySnapshot)>);

impl DirectoryCheck {
    pub fn new(snapshots: Vec<(InstanceRoot, InstanceDirectorySnapshot)>) -> Self {
        Self(snapshots)
    }

    fn run(self, paths: &DataRoot, events: &DesktopEvents) -> Vec<DirectoryUpdate> {
        self.0
            .into_iter()
            .filter_map(|(root, previous)| {
                let version = root.state_version(paths, events);
                let discovery = discover_changed_root(&paths.0, &root, &previous)?;
                Some(DirectoryUpdate {
                    root,
                    previous,
                    discovery,
                    version,
                })
            })
            .collect()
    }
}

pub struct DirectoryUpdate {
    root: InstanceRoot,
    previous: InstanceDirectorySnapshot,
    discovery: InstanceDiscovery,
    version: Option<NonZeroU64>,
}

impl DirectoryUpdate {
    pub fn root(&self) -> &InstanceRoot {
        &self.root
    }

    pub fn matches(&self, current: &InstanceDiscovery) -> bool {
        current.directory_snapshot().same_scan(&self.previous)
    }

    pub fn into_discovery(self) -> (InstanceDiscovery, Option<NonZeroU64>) {
        (self.discovery, self.version)
    }
}

pub fn check_directories(
    events: &DesktopEvents,
    data: DataRoot,
    check: DirectoryCheck,
) -> Reply<Vec<DirectoryUpdate>, InstanceReadError> {
    let scope = events.root_events(data.identity()).scope().event_scope();
    let envelope = EventEnvelope::new(scope, EventOrigin::System, DirectoryRead(check));
    let reader = events.clone();
    events.query(envelope, DIRECTORY_READ, move |check| async move {
        blocking(move || check.0.run(&data, &reader)).await
    })
}

async fn blocking<T: Send + 'static>(
    read: impl FnOnce() -> T + Send + 'static,
) -> Result<T, InstanceReadError> {
    tokio::task::spawn_blocking(read)
        .await
        .map_err(|_| SchedulerError::Interrupted.into())
}
