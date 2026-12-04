// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Coordinates instance rename jobs with the rest of the panel.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axlauncher_core::desktop::bootstrap::DataRoot;
use axlauncher_core::desktop::instance_model::Instance;
use axlauncher_core::desktop::instance_settings::InstanceTarget;
use axlauncher_ui::{
    App, AsyncApp, Button, ButtonVariants, Context, Disableable, ElementId, Sizable, Task,
    WeakEntity, Window,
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
        let Some(target) = InstanceTarget::for_root(entry, &paths).map(Arc::new) else {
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
        paths: DataRoot,
        target: Arc<InstanceTarget>,
        name: String,
        folder: Option<String>,
        cx: &mut App,
    ) -> Result<Task<Result<(), String>>, String> {
        root.update(cx, |view, cx| {
            view.start_rename(paths, target, name, folder, cx)
        })
        .map_err(|error| error.to_string())?
    }

    fn start_rename(
        &mut self,
        paths: DataRoot,
        target: Arc<InstanceTarget>,
        name: String,
        folder: Option<String>,
        cx: &mut Context<'_, Self>,
    ) -> Result<Task<Result<(), String>>, String> {
        let directory = target.directory();
        let same_paths = self.paths.as_ref().is_some_and(|current| {
            current.root() == paths.root() && current.profiles() == paths.profiles()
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
        let reply = target
            .clone()
            .submit_rename(paths, self.events.clone(), name, folder);
        cx.notify();
        Ok(cx.spawn(async move |view, cx| {
            let result = reply.await.map_err(|error| error.to_string());
            Self::apply_rename(view, target.directory(), result, cx)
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
