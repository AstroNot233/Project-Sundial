//! Cold edits validated by the embedded settings worker and committed by state.

use super::data::DataRoot;
use super::instances::CommitSelection;
use std::fmt;
use std::path::{Path, PathBuf};

use axlauncher_domain::{
    is_visible_instance_name,
    memory::{MaximumHeap, MemoryAllocation},
};
use axlauncher_event::ReserveError;
use axlauncher_state::profile::{
    self, DiscoveredProfile, Profile, ProfileFolderName, ProfileUpdateError,
};
use axlauncher_state::{self as state, SettingsError};
use axlauncher_storage::{DataDir, DataPath};
use axlauncher_worker::instance_settings::{
    self, Edit, GlobalHeap, InvalidEdit, Reply, ValidatedEdit,
};

use super::instance_model::{Instance, InstanceId, InstanceKey};
use super::on_worker;
use super::{
    events::DesktopEvents,
    instances::{DesktopInstances, InstanceChange, InstanceFolderMove},
};

pub use axlauncher_worker::instance_settings::InstanceHeap;

mod facade;
mod native;
pub use facade::{
    submit_deletion, submit_heap, submit_isolation, submit_rename, submit_unlink_pack,
};

/// Cancels a pending desktop edit without granting the caller commit access.
#[derive(Clone, Default)]
pub struct EditCancellation(axlauncher_worker::Cancellation);

impl EditCancellation {
    pub fn cancel(&self) {
        self.0.cancel();
    }
}

/// Portable folder-name validation without a filesystem read.
pub fn validate_folder_name(name: &str) -> std::io::Result<()> {
    ProfileFolderName::new(name).map(drop)
}

/// The instance viewed by the caller, including its stable identity and edit baselines.
pub struct InstanceTarget {
    directory: PathBuf,
    id: String,
    heap: Option<MaximumHeap>,
    name: String,
    data_root: PathBuf,
    profile_root: PathBuf,
    native: Option<native::Target>,
}

impl InstanceTarget {
    pub(super) fn instances(&self, root: &DataRoot, events: &DesktopEvents) -> DesktopInstances {
        match &self.native {
            Some(native) => native.instances(&root.0, events),
            None => DesktopInstances::new(root.clone(), events),
        }
    }

    pub fn for_root(entry: &Instance, data: &DataRoot) -> Option<Self> {
        Self::from_instance(entry, &data.0)
    }

    pub fn from_instance(entry: &Instance, data: &DataDir) -> Option<Self> {
        let location = entry.location();
        if let Some(profile) = entry.profile() {
            return Some(Self::for_profile(location.directory(), profile, data));
        }
        let root = location.registered_root()?;
        let folder = entry.name().to_owned();
        Some(Self {
            directory: location.directory().to_owned(),
            id: folder.clone(),
            heap: entry.game().and_then(|game| game.memory()),
            name: entry.name().to_owned(),
            data_root: data.identity().to_owned(),
            profile_root: data.path(DataPath::Profiles).to_owned(),
            native: Some(native::Target::new(
                root.clone(),
                location.tree().clone(),
                folder,
                location.working_directory().to_owned(),
            )),
        })
    }

    pub fn new(entry: &DiscoveredProfile, data: &DataDir) -> Self {
        Self::for_profile(&entry.directory, &entry.profile, data)
    }

    fn for_profile(directory: &Path, profile: &Profile, data: &DataDir) -> Self {
        Self {
            directory: directory.to_path_buf(),
            id: profile.id().to_owned(),
            heap: profile.memory(),
            name: profile.name().to_owned(),
            data_root: data.identity().to_owned(),
            profile_root: data.path(DataPath::Profiles).to_owned(),
            native: None,
        }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn is_minecraft(&self) -> bool {
        self.native.is_some()
    }

    pub fn matches(&self, entry: &Instance) -> bool {
        self.directory == entry.location().directory() && self.event_id() == entry.id()
    }

    fn event_id(&self) -> InstanceId {
        if let Some(native) = &self.native {
            return native.event_id();
        }
        InstanceId::from_profile(self.id()).expect("validated profile UUID")
    }

    fn check_scope(&self, data: &DataDir) -> Result<(), EditError> {
        if self.data_root != data.identity() {
            return Err(EditError::ChangedScope);
        }
        if let Some(native) = &self.native {
            return native.check_scope(data);
        }
        if self.profile_root != data.path(DataPath::Profiles)
            || self.directory.parent() != Some(&self.profile_root)
            || self.directory.file_name().is_none()
        {
            return Err(EditError::ChangedScope);
        }
        Ok(())
    }

    fn commit_heap(
        &self,
        data: &DataDir,
        events: &DesktopEvents,
        memory: Option<MaximumHeap>,
        cancel: &EditCancellation,
    ) -> Result<Option<MaximumHeap>, EditError> {
        if let Some(native) = &self.native {
            return native.set_heap(data, events, self.heap, memory, cancel);
        }
        let instances = DesktopInstances::new(data.clone(), events);
        commit_heap(&instances, self, memory, cancel)
    }

    pub fn rename_minecraft(
        &self,
        data: &DataDir,
        events: &DesktopEvents,
        name: &str,
        cancel: &EditCancellation,
    ) -> Result<PathBuf, EditError> {
        let native = self.native.as_ref().ok_or(EditError::ChangedScope)?;
        let name = checked_name(data, self, name, cancel)?;
        native.rename(data, events, &name, cancel)
    }

    pub fn set_isolation(
        &self,
        data: &DataDir,
        events: &DesktopEvents,
        isolated: bool,
    ) -> Result<(), EditError> {
        let native = self.native.as_ref().ok_or(EditError::ChangedScope)?;
        self.check_scope(data)?;
        native.set_isolation(data, events, isolated)
    }

    pub fn delete(
        &self,
        data: &DataDir,
        events: &DesktopEvents,
    ) -> Result<axlauncher_storage::FolderRemoval, String> {
        self.check_scope(data).map_err(|error| error.to_string())?;
        if let Some(native) = &self.native {
            return native
                .remove(data, events)
                .map_err(|error| error.to_string());
        }
        DesktopInstances::new(data.clone(), events)
            .delete(self.directory(), self.id())
            .map_err(|error| error.to_string())
    }
}

#[derive(Debug)]
pub enum EditError {
    Worker(String),
    InvalidHeap,
    InvalidName,
    ChangedScope,
    Linked,
    ContentBusy(std::io::Error),
    Admission(ReserveError),
    Settings(SettingsError),
    Instance(ProfileUpdateError),
    Native(std::io::Error),
    Java(state::javas::JavasError),
    Cancelled,
}

impl fmt::Display for EditError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Worker(error) => formatter.write_str(error),
            Self::InvalidHeap => write!(
                formatter,
                "The maximum heap must be at least {} MiB.",
                MaximumHeap::MINIMUM_MIB
            ),
            Self::InvalidName => write!(formatter, "The instance name must be visible text."),
            Self::ChangedScope => write!(
                formatter,
                "This instance changed. Reopen the editor to continue."
            ),
            Self::Linked => {
                formatter.write_str("Unlink the modpack before turning off instance isolation.")
            }
            Self::Settings(error) => error.fmt(formatter),
            Self::Admission(error) => error.fmt(formatter),
            Self::ContentBusy(error) => error.fmt(formatter),
            Self::Instance(error) => error.fmt(formatter),
            Self::Native(error) => error.fmt(formatter),
            Self::Java(error) => error.fmt(formatter),
            Self::Cancelled => write!(formatter, "The settings edit was cancelled."),
        }
    }
}

impl std::error::Error for EditError {}

/// An explicit instance heap remains explicit even when it equals the default.
pub fn set_instance_heap(
    data: &DataDir,
    events: &DesktopEvents,
    instance: &InstanceTarget,
    choice: InstanceHeap,
    cancel: &EditCancellation,
) -> Result<Option<MaximumHeap>, EditError> {
    instance.check_scope(data)?;
    let edit = Edit::InstanceHeap(choice);
    let ValidatedEdit::InstanceHeap(memory) = checked(data, &edit, cancel)? else {
        return Err(different_edit());
    };
    instance.commit_heap(data, events, memory, cancel)
}

fn commit_heap(
    instances: &DesktopInstances,
    instance: &InstanceTarget,
    memory: Option<MaximumHeap>,
    cancel: &EditCancellation,
) -> Result<Option<MaximumHeap>, EditError> {
    let commits = instances
        .begin_change(CommitSelection::MayChange)
        .map_err(EditError::Admission)?;
    let saved = profile::set_memory_if_current(
        instance.directory(),
        instance.id(),
        instance.heap,
        memory,
        || cancel.0.begin_commit(),
    )
    .map_err(EditError::Instance)?;
    let saved = saved.memory();
    if saved != instance.heap {
        commits.publish(
            Some(instance.event_id()),
            InstanceChange::HeapChanged(saved),
        );
    }
    Ok(saved)
}

/// Renaming edits the portable display name without changing the UUID or paths.
pub fn rename(
    data: &DataDir,
    events: &DesktopEvents,
    instance: &InstanceTarget,
    name: &str,
    cancel: &EditCancellation,
) -> Result<Profile, EditError> {
    if instance.is_minecraft() {
        return Err(EditError::ChangedScope);
    }
    let name = checked_name(data, instance, name, cancel)?;
    let instances = DesktopInstances::new(data.clone(), events);
    commit_name(&instances, instance, &name, cancel)
}

fn commit_name(
    instances: &DesktopInstances,
    instance: &InstanceTarget,
    name: &str,
    cancel: &EditCancellation,
) -> Result<Profile, EditError> {
    let commits = instances
        .begin_change(CommitSelection::MayChange)
        .map_err(EditError::Admission)?;
    let saved = profile::rename_if_current(
        instance.directory(),
        instance.id(),
        &instance.name,
        name,
        || cancel.0.begin_commit(),
    )
    .map_err(EditError::Instance)?;
    if saved.instance.name != instance.name {
        commits.publish(
            Some(instance.event_id()),
            InstanceChange::Renamed {
                display_name_changed: true,
                folder: None,
            },
        );
    }
    Ok(saved)
}

/// Keeps the display name and folder move in one profile writer operation.
pub fn rename_with_folder(
    data: &DataDir,
    events: &DesktopEvents,
    instance: &InstanceTarget,
    name: &str,
    folder: &ProfileFolderName,
    cancel: &EditCancellation,
) -> Result<PathBuf, EditError> {
    if instance.is_minecraft() {
        return Err(EditError::ChangedScope);
    }
    let name = checked_name(data, instance, name, cancel)?;
    let _workspace = super::data::lock_active_workspace(data)
        .map_err(|error| EditError::ContentBusy(std::io::Error::other(error)))?;
    let _released = events
        .release_content(instance.directory())
        .map_err(EditError::ContentBusy)?;
    let instances = DesktopInstances::new(data.clone(), events);
    let commits = instances
        .begin_change(CommitSelection::MayChange)
        .map_err(EditError::Admission)?;
    let destination = profile::rename_with_folder_if_current(
        data,
        instance.directory(),
        instance.id(),
        &instance.name,
        &name,
        folder,
        || cancel.0.begin_commit(),
    )
    .map_err(EditError::Instance)?;
    let display_name_changed = name != instance.name;
    let folder = (destination != instance.directory())
        .then(|| InstanceFolderMove::new(instance.directory(), &destination));
    if display_name_changed || folder.is_some() {
        commits.publish(
            Some(instance.event_id()),
            InstanceChange::Renamed {
                display_name_changed,
                folder,
            },
        );
    }
    Ok(destination)
}

fn checked_name(
    data: &DataDir,
    instance: &InstanceTarget,
    name: &str,
    cancel: &EditCancellation,
) -> Result<String, EditError> {
    instance.check_scope(data)?;
    let edit = Edit::Rename(name.to_owned());
    match checked(data, &edit, cancel)? {
        ValidatedEdit::Rename(name) => Ok(name),
        _ => Err(different_edit()),
    }
}

fn checked(
    data: &DataDir,
    edit: &Edit,
    cancel: &EditCancellation,
) -> Result<ValidatedEdit, EditError> {
    on_worker(async {
        tokio::select! {
            biased;
            () = cancel.0.cancelled() => Err(EditError::Cancelled),
            reply = check_edit(data, edit) => reply,
        }
    })
    .map_err(|error| EditError::Worker(error.to_string()))?
}

pub(super) async fn check_edit(data: &DataDir, edit: &Edit) -> Result<ValidatedEdit, EditError> {
    let reply = instance_settings::validate(data, edit)
        .await
        .map_err(EditError::Worker)?;
    verify_reply(edit, reply)
}

fn verify_reply(edit: &Edit, reply: Reply) -> Result<ValidatedEdit, EditError> {
    let accepted = match reply {
        Reply::Validated(accepted) => accepted,
        Reply::Rejected(InvalidEdit::InvalidHeap) => return Err(EditError::InvalidHeap),
        Reply::Rejected(InvalidEdit::InvalidName) => return Err(EditError::InvalidName),
    };
    if matches_edit(edit, &accepted) {
        return Ok(accepted);
    }
    Err(different_edit())
}

pub(super) fn different_edit() -> EditError {
    EditError::Worker("The settings worker returned a different edit.".into())
}

fn matches_edit(edit: &Edit, accepted: &ValidatedEdit) -> bool {
    match (edit, accepted) {
        (
            Edit::GlobalHeap(GlobalHeap::Automatic),
            ValidatedEdit::GlobalHeap(MemoryAllocation::Automatic),
        )
        | (Edit::InstanceHeap(InstanceHeap::Inherit), ValidatedEdit::InstanceHeap(None)) => true,
        (
            Edit::GlobalHeap(GlobalHeap::ManualMib(mib)),
            ValidatedEdit::GlobalHeap(MemoryAllocation::Manual(heap)),
        )
        | (
            Edit::InstanceHeap(InstanceHeap::ManualMib(mib)),
            ValidatedEdit::InstanceHeap(Some(heap)),
        ) => *mib == heap.mib(),
        (Edit::Rename(input), ValidatedEdit::Rename(name)) => {
            input.trim() == name && is_visible_instance_name(name)
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "../../../../tests/backend/core/src/desktop/instance_settings.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../tests/backend/core/src/desktop/instance_settings/commits.rs"]
mod commit_tests;
