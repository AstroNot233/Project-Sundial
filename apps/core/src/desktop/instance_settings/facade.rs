use std::sync::Arc;

use axlauncher_scheduler_backend::Reply;

use super::{
    DataRoot, DesktopEvents, EditCancellation, EditError, InstanceHeap, InstanceTarget, PathBuf,
    rename, rename_with_folder, set_instance_heap,
};
use crate::desktop::instance_pipeline::{InstanceCommandError, edit_error, submit};

use crate::desktop::instances::InstanceRemoval;
use axlauncher_state::profile::ProfileFolderName;

pub fn submit_rename(
    target: Arc<InstanceTarget>,
    root: DataRoot,
    events: DesktopEvents,
    name: String,
    folder: Option<String>,
) -> Reply<PathBuf, InstanceCommandError> {
    let worker = events.clone();
    submit(
        &events,
        target.instances(&root, &events).scope(),
        move || {
            let folder = folder
                .as_deref()
                .map(ProfileFolderName::new)
                .transpose()
                .map_err(edit_error)?;
            rename_target(&target, &root, &worker, &name, folder.as_ref()).map_err(edit_error)
        },
    )
}

pub fn submit_isolation(
    target: Arc<InstanceTarget>,
    root: DataRoot,
    events: DesktopEvents,
    isolated: bool,
) -> Reply<(), InstanceCommandError> {
    let worker = events.clone();
    submit(
        &events,
        target.instances(&root, &events).scope(),
        move || {
            target
                .set_isolation(&root.0, &worker, isolated)
                .map_err(edit_error)
        },
    )
}

pub fn submit_deletion(
    target: Arc<InstanceTarget>,
    root: DataRoot,
    events: DesktopEvents,
) -> Reply<InstanceRemoval, InstanceCommandError> {
    let worker = events.clone();
    submit(
        &events,
        target.instances(&root, &events).scope(),
        move || {
            target
                .delete(&root.0, &worker)
                .map(InstanceRemoval::from)
                .map_err(InstanceCommandError::Edit)
        },
    )
}

pub fn submit_heap(
    target: Arc<InstanceTarget>,
    root: DataRoot,
    events: DesktopEvents,
    choice: InstanceHeap,
    cancel: EditCancellation,
) -> Reply<(), InstanceCommandError> {
    let worker = events.clone();
    submit(
        &events,
        target.instances(&root, &events).scope(),
        move || {
            set_instance_heap(&root.0, &worker, &target, choice, &cancel)
                .map(|_| ())
                .map_err(edit_error)
        },
    )
}
fn rename_target(
    target: &InstanceTarget,
    root: &DataRoot,
    events: &DesktopEvents,
    name: &str,
    folder: Option<&ProfileFolderName>,
) -> Result<PathBuf, EditError> {
    let cancel = EditCancellation::default();
    if target.is_minecraft() {
        return target.rename_minecraft(&root.0, events, name, &cancel);
    }
    match folder {
        Some(folder) => rename_with_folder(&root.0, events, target, name, folder, &cancel),
        None => {
            rename(&root.0, events, target, name, &cancel).map(|_| target.directory().to_owned())
        }
    }
}
