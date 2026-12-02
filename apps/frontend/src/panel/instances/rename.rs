// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Coordinates instance rename jobs with the rest of the panel.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axlauncher_core::desktop::events::DesktopEvents;
use axlauncher_core::desktop::instance_model::Instance;
use axlauncher_core::desktop::instance_settings::{self, EditCancellation, InstanceTarget};
use axlauncher_core::state::profile::ProfileFolderName;
use axlauncher_core::storage::{DataDir, DataPath};
use axlauncher_ui::{
    App, AppContext, AsyncApp, Button, ButtonVariants, Context, Disableable, ElementId, Sizable,
    Task, WeakEntity, Window,
};

mod dialog;
use super::{InstanceOperation, RootView};

impl RootView {
    pub(super) fn rename_instance_button(
        &self,
        entry: &Instance,
        cx: &Context<'_, Self>,
    ) -> Option<Button> {
        let directory = entry.location().directory().to_path_buf();
        let id = ElementId::Name(format!("rename:{}", directory.display()).into());
        Some(
            Button::new(id)
                .small()
                .ghost()
                .label("Rename…")
                .accessibility_label(format!("Rename {}", entry.name()))
                .disabled(self.instance_files_busy(&directory))
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.open_rename(&directory, window, cx);
                })),
        )
    }

    fn open_rename(&self, directory: &Path, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((entry, paths)) = self.instances.find(directory).zip(self.paths.clone()) else {
            return;
        };
        let Some(target) = InstanceTarget::from_instance(entry, &paths).map(Arc::new) else {
            return;
        };
        let root = cx.weak_entity();
        let name = entry.name().to_owned();
        dialog::open(
            name,
            target.is_minecraft(),
            window,
            cx,
            move |name, folder, cx| {
                Self::request_rename(&root, paths.clone(), target.clone(), name, folder, cx)
            },
        );
    }

    fn request_rename(
        root: &WeakEntity<Self>,
        paths: DataDir,
        target: Arc<InstanceTarget>,
        name: String,
        folder: Option<ProfileFolderName>,
        cx: &mut App,
    ) -> Result<Task<Result<(), String>>, String> {
        root.update(cx, |view, cx| {
            view.start_rename(paths, target, name, folder, cx)
        })
        .map_err(|error| error.to_string())?
    }

    fn start_rename(
        &mut self,
        paths: DataDir,
        target: Arc<InstanceTarget>,
        name: String,
        folder: Option<ProfileFolderName>,
        cx: &mut Context<'_, Self>,
    ) -> Result<Task<Result<(), String>>, String> {
        let directory = target.directory();
        let same_paths = self.paths.as_ref().is_some_and(|current| {
            current.path(DataPath::Root) == paths.path(DataPath::Root)
                && current.path(DataPath::Profiles) == paths.path(DataPath::Profiles)
        });
        if !same_paths
            || self
                .instances
                .find(directory)
                .is_none_or(|entry| !target.matches(entry))
        {
            return Err("This instance changed. Reopen the dialog to continue.".into());
        }
        if self.instance_files_busy(directory) {
            return Err(
                "Close Minecraft or let the current instance operation finish before renaming."
                    .into(),
            );
        }
        self.instance_operations
            .begin(directory.to_owned(), InstanceOperation::Rename);
        let events = self.events.clone();
        let request_target = target.clone();
        let task = cx.background_spawn(async move {
            save_rename(&paths, &events, &request_target, &name, folder)
        });
        cx.notify();
        Ok(cx.spawn(async move |view, cx| {
            Self::apply_rename(view, target.directory(), task.await, cx)
        }))
    }

    fn apply_rename(
        view: WeakEntity<Self>,
        original: &Path,
        result: Result<PathBuf, String>,
        cx: &mut AsyncApp,
    ) -> Result<(), String> {
        view.update(cx, |view, cx| {
            view.finish_rename(original, result.as_deref().ok(), cx)
        })
        .map_err(|error| error.to_string())?;
        result.map(|_| ())
    }

    fn finish_rename(
        &mut self,
        original: &Path,
        destination: Option<&Path>,
        cx: &mut Context<'_, Self>,
    ) {
        self.instance_operations
            .finish(original, InstanceOperation::Rename);
        if let Some(destination) = destination.filter(|path| *path != original)
            && let Some(launch) = self.launches.remove(original)
        {
            self.launches.insert(destination.to_owned(), launch);
        }
        cx.notify();
    }
}

fn save_rename(
    paths: &DataDir,
    events: &DesktopEvents,
    target: &InstanceTarget,
    name: &str,
    folder: Option<ProfileFolderName>,
) -> Result<PathBuf, String> {
    let cancel = EditCancellation::default();
    if target.is_minecraft() {
        return target
            .rename_minecraft(paths, events, name, &cancel)
            .map_err(|error| error.to_string());
    }
    let renamed = match folder {
        Some(folder) => {
            instance_settings::rename_with_folder(paths, events, target, name, &folder, &cancel)
        }
        None => instance_settings::rename(paths, events, target, name, &cancel)
            .map(|_| target.directory().to_owned()),
    };
    renamed.map_err(|error| error.to_string())
}
