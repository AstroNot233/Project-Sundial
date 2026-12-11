// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Profile folder commands and their confirmation flow.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axlauncher_core::desktop::bootstrap::DataRoot;
use axlauncher_core::desktop::instance_queries::open_folder;
use axlauncher_core::desktop::instances::{InstanceCommandError, InstanceRemoval};
use axlauncher_core::desktop::{
    instance_model::Instance,
    instance_settings::{InstanceTarget, submit_deletion, submit_isolation},
};
use axlauncher_ui::{
    App, AsyncWindowContext, Button, ConfirmationKind, Context, Disableable, ElementId,
    NotificationType, Sizable, WeakEntity, Window, WindowExt, open_quiet_confirmation, quiet_toast,
};

use super::{InstanceOperation, RootView};
use crate::i18n::tr;

#[derive(Clone)]
struct InstanceFolder {
    paths: DataRoot,
    directory: PathBuf,
    target: Arc<InstanceTarget>,
    name: String,
}

impl RootView {
    pub(super) fn instance_folder_is_busy(&self, directory: &Path) -> bool {
        self.instance_operations
            .is(directory, InstanceOperation::Delete)
            || self
                .instance_operations
                .is(directory, InstanceOperation::Rename)
            || self
                .instance_operations
                .is(directory, InstanceOperation::Isolation)
    }

    pub(super) fn instance_isolation_button(
        &self,
        entry: &Instance,
        cx: &Context<'_, Self>,
    ) -> Option<Button> {
        let location = entry.location();
        let isolated = location.minecraft_isolated()?;
        let paths = self.paths.clone()?;
        let target = Arc::new(InstanceTarget::for_root(entry, &paths)?);
        let directory = location.directory();
        Some(
            Button::new(ElementId::Name(
                format!("isolation:{}", directory.display()).into(),
            ))
            .small()
            .label(if isolated {
                "Use Shared Game Folder"
            } else {
                "Use Instance Game Folder"
            })
            .disabled(self.instance_files_busy(directory))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.change_isolation(paths.clone(), Arc::clone(&target), !isolated, window, cx);
            })),
        )
    }

    fn change_isolation(
        &mut self,
        paths: DataRoot,
        target: Arc<InstanceTarget>,
        isolated: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let directory = target.directory().to_owned();
        if self.instance_files_busy(&directory) {
            return;
        }
        self.instance_operations
            .begin(directory.clone(), InstanceOperation::Isolation);
        let reply = submit_isolation(target, paths, self.events.clone(), isolated);
        cx.spawn_in(window, async move |view, cx| {
            let result = reply.await;
            Self::apply_isolation(view, cx, directory, result);
        })
        .detach();
        cx.notify();
    }

    fn apply_isolation(
        view: WeakEntity<Self>,
        cx: &mut AsyncWindowContext,
        directory: PathBuf,
        result: Result<(), InstanceCommandError>,
    ) {
        let _ = view.update_in(cx, |view, window, cx| {
            view.instance_operations
                .finish(&directory, InstanceOperation::Isolation);
            Self::report_isolation(result, window, cx);
        });
    }

    fn report_isolation(
        result: Result<(), InstanceCommandError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Err(error) = result {
            let message = match error {
                InstanceCommandError::Linked => tr(cx, "modpack-link.isolation-linked").to_owned(),
                error => error.to_string(),
            };
            window.push_notification(quiet_toast(NotificationType::Error, message, cx), cx);
        }
        cx.notify();
    }

    pub(super) fn instance_folder_buttons(
        &self,
        entry: &Instance,
        cx: &Context<'_, Self>,
    ) -> Vec<Button> {
        let directory = entry.location().directory();
        let name = entry.name();
        let deleting = self
            .instance_operations
            .is(directory, InstanceOperation::Delete);
        let open_directory = directory.to_path_buf();
        let delete_directory = directory.to_path_buf();
        let open = Button::new(ElementId::Name(
            format!("open-folder:{}", directory.display()).into(),
        ))
        .small()
        .label("Open Folder")
        .accessibility_label(format!("Open Folder for {name}"))
        .disabled(self.instance_folder_is_busy(directory))
        .on_click(cx.listener(move |view, _, window, cx| {
            view.open_instance_folder(&open_directory, window, cx);
        }));
        vec![
            open,
            Button::new(ElementId::Name(
                format!("delete:{}", directory.display()).into(),
            ))
            .small()
            .label(if deleting { "Deleting…" } else { "Delete…" })
            .accessibility_label(format!("Delete {name}"))
            .disabled(self.instance_files_busy(directory))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.confirm_instance_deletion(&delete_directory, window, cx);
            })),
        ]
    }

    pub(in crate::panel) fn instance_files_busy(&self, directory: &Path) -> bool {
        self.instance_folder_is_busy(directory)
            || self
                .launches
                .get(directory)
                .is_some_and(|(_, launch)| launch.is_active())
            || self.exports.contains_key(directory)
    }

    fn instance_folder(&self, directory: &Path) -> Option<InstanceFolder> {
        let entry = self.instances.find(directory)?;
        let paths = self.paths.clone()?;
        Some(InstanceFolder {
            target: Arc::new(InstanceTarget::for_root(entry, &paths)?),
            paths,
            directory: entry.location().directory().to_path_buf(),
            name: entry.name().to_owned(),
        })
    }

    fn open_instance_folder(
        &self,
        directory: &Path,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((entry, data)) = self
            .instances
            .find(directory)
            .cloned()
            .zip(self.paths.clone())
        else {
            return;
        };
        let reply = open_folder(&self.events, data, entry);
        cx.spawn_in(window, async move |_, cx| {
            Self::report_open_folder(reply.await, cx);
        })
        .detach();
    }

    fn report_open_folder(result: Result<(), InstanceCommandError>, cx: &mut AsyncWindowContext) {
        let Err(error) = result else { return };
        if let Err(error) = cx.update(|window, cx| {
            let notification = quiet_toast(NotificationType::Error, error.to_string(), cx)
                .title("Could not open the instance folder");
            window.push_notification(notification, cx);
        }) {
            tracing::debug!(%error, "instance folder feedback window closed");
        }
    }

    fn confirm_instance_deletion(
        &self,
        directory: &Path,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(folder) = self.instance_folder(directory) else {
            return;
        };
        let view = cx.weak_entity();
        open_quiet_confirmation(
            window,
            cx,
            ConfirmationKind::Destructive,
            format!("Delete “{}”?", folder.name),
            deletion_description(folder.target.is_minecraft()),
            ("Cancel", "Delete"),
            move |window, cx| Self::submit_deletion(&view, &folder, window, cx),
        );
    }

    fn submit_deletion(
        view: &WeakEntity<Self>,
        folder: &InstanceFolder,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(view) = view.upgrade() else { return };
        let folder = folder.clone();
        view.update(cx, |view, cx| view.delete_instance(folder, window, cx));
    }

    fn delete_instance(
        &mut self,
        folder: InstanceFolder,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let current_root = self.paths.as_ref().map(DataRoot::profiles);
        let current = self.instances.find(&folder.directory);
        if current_root != Some(folder.paths.profiles())
            || current.is_none_or(|entry| !folder.target.matches(entry))
        {
            window.push_notification(
                quiet_toast(
                    NotificationType::Error,
                    "This instance changed. Reopen the confirmation to continue.",
                    cx,
                ),
                cx,
            );
            return;
        }
        if self.instance_files_busy(&folder.directory) {
            window.push_notification(
                quiet_toast(
                    NotificationType::Error,
                    "Close Minecraft or let the installation finish before deleting this instance.",
                    cx,
                ),
                cx,
            );
            return;
        }
        self.instance_operations
            .begin(folder.directory.clone(), InstanceOperation::Delete);
        let deletion = submit_deletion(
            folder.target.clone(),
            folder.paths.clone(),
            self.events.clone(),
        );
        cx.spawn_in(window, async move |view, cx| {
            Self::apply_deletion(
                view,
                &folder,
                deletion.await.map_err(|error| error.to_string()),
                cx,
            );
        })
        .detach();
        cx.notify();
    }

    fn apply_deletion(
        view: WeakEntity<Self>,
        folder: &InstanceFolder,
        result: Result<InstanceRemoval, String>,
        cx: &mut AsyncWindowContext,
    ) {
        let _ = view.update_in(cx, |view, window, cx| {
            view.finish_deletion(folder, result, window, cx);
        });
    }

    fn finish_deletion(
        &mut self,
        folder: &InstanceFolder,
        result: Result<InstanceRemoval, String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.instance_operations
            .finish(&folder.directory, InstanceOperation::Delete);
        let name = &folder.name;
        cx.notify();
        let removal = match result {
            Ok(removal) => removal,
            Err(error) => {
                let notification = quiet_toast(NotificationType::Error, error, cx)
                    .title(format!("Could not delete {name}"));
                return window.push_notification(notification, cx);
            }
        };
        self.launches.remove(&folder.directory);
        let message = match removal {
            InstanceRemoval::Recycled => format!("Moved {name} to the recycle bin"),
            InstanceRemoval::PermanentlyDeleted => format!("Permanently deleted {name}"),
        };
        self.show_operation_success(message);
    }
}

fn deletion_description(minecraft: bool) -> String {
    let mut description = String::from(
        "The instance folder and all its files will go to the recycle bin, or be permanently deleted if the recycle bin is unavailable.",
    );
    if !minecraft {
        description
            .push_str(" Restoring it from the recycle bin gives its folder a temporary name.");
    }
    description
}
