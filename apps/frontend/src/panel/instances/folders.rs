// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Profile folder commands and their confirmation flow.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axlauncher_core::desktop::{
    instance_model::Instance,
    instance_settings::{self, InstanceTarget},
};
use axlauncher_core::state::profile;
use axlauncher_core::storage::{DataDir, DataPath, FolderRemoval};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    App, AsyncWindowContext, Button, ButtonVariants, Context, DialogFooter, Disableable, ElementId,
    Notification, Sizable, WeakEntity, Window, WindowExt,
};

use super::{InstanceOperation, RootView};

#[derive(Clone)]
struct InstanceFolder {
    paths: DataDir,
    directory: PathBuf,
    target: Arc<InstanceTarget>,
    name: String,
}

impl RootView {
    pub(super) fn instance_isolation_button(
        &self,
        entry: &Instance,
        cx: &Context<'_, Self>,
    ) -> Option<Button> {
        let location = entry.location();
        let isolated = location.minecraft_isolated()?;
        let paths = self.paths.clone()?;
        let target = Arc::new(InstanceTarget::from_instance(entry, &paths)?);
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
        paths: DataDir,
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
        let events = self.events.clone();
        let task =
            cx.background_spawn(async move { target.set_isolation(&paths, &events, isolated) });
        cx.spawn_in(window, async move |view, cx| {
            let result = task.await;
            Self::apply_isolation(view, cx, directory, result);
        })
        .detach();
        cx.notify();
    }

    fn apply_isolation(
        view: WeakEntity<Self>,
        cx: &mut AsyncWindowContext,
        directory: PathBuf,
        result: Result<(), instance_settings::EditError>,
    ) {
        let _ = view.update_in(cx, |view, window, cx| {
            view.instance_operations
                .finish(&directory, InstanceOperation::Isolation);
            Self::report_isolation(result, window, cx);
        });
    }

    fn report_isolation(
        result: Result<(), instance_settings::EditError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Err(error) = result {
            window.push_notification(Notification::error(error.to_string()), cx);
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
        .ghost()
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
            .ghost()
            .label(if deleting { "Deleting…" } else { "Delete…" })
            .accessibility_label(format!("Delete {name}"))
            .disabled(self.instance_files_busy(directory))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.confirm_instance_deletion(&delete_directory, window, cx);
            })),
        ]
    }

    pub(super) fn instance_files_busy(&self, directory: &Path) -> bool {
        self.instance_operations
            .is(directory, InstanceOperation::Install)
            || self.instance_folder_is_busy(directory)
            || self
                .launches
                .get(directory)
                .is_some_and(|(_, launch)| launch.is_active())
    }

    fn instance_folder(&self, directory: &Path) -> Option<InstanceFolder> {
        let entry = self.instances.find(directory)?;
        let paths = self.paths.clone()?;
        Some(InstanceFolder {
            target: Arc::new(InstanceTarget::from_instance(entry, &paths)?),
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
        let Some(entry) = self.instances.find(directory) else {
            return;
        };
        let folder = self.instance_folder(directory);
        let directory = entry.location().directory().to_path_buf();
        let task = cx.background_spawn(async move { open_folder(folder, &directory) });
        cx.spawn_in(window, async move |_, cx| {
            Self::report_open_folder(task.await, cx);
        })
        .detach();
    }

    fn report_open_folder(result: io::Result<()>, cx: &mut AsyncWindowContext) {
        let Err(error) = result else { return };
        let notification =
            Notification::error(error.to_string()).title("Could not open the instance folder");
        let _ = cx.update(|window, cx| window.push_notification(notification, cx));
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
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let target = folder.clone();
            let view = view.clone();
            let cancel = Button::new("cancel-delete-instance")
                .label("Cancel")
                .on_click(|_, window, cx| window.close_dialog(cx));
            let delete = Button::new("confirm-delete-instance")
                .danger()
                .label("Delete")
                .on_click(move |_, window, cx| Self::submit_deletion(&view, &target, window, cx));
            dialog
                .title(format!("Delete “{}”?", folder.name))
                .description(deletion_description(folder.target.is_minecraft()))
                // Enter on the dialog itself must not commit a destructive action.
                .on_ok(|_, _, _| false)
                .footer(DialogFooter::new().child(cancel).child(delete))
        });
    }

    fn submit_deletion(
        view: &WeakEntity<Self>,
        target: &InstanceFolder,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.close_dialog(cx);
        let _ = view.update(cx, |view, cx| {
            view.delete_instance(target.clone(), window, cx)
        });
    }

    fn delete_instance(
        &mut self,
        folder: InstanceFolder,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let current_root = self
            .paths
            .as_ref()
            .map(|paths| paths.path(DataPath::Profiles));
        let current = self.instances.find(&folder.directory);
        if current_root != Some(folder.paths.path(DataPath::Profiles))
            || current.is_none_or(|entry| !folder.target.matches(entry))
        {
            window.push_notification(
                Notification::error("This instance changed. Reopen the confirmation to continue."),
                cx,
            );
            return;
        }
        if self.instance_files_busy(&folder.directory) {
            window.push_notification(
                Notification::error(
                    "Close Minecraft or let the installation finish before deleting this instance.",
                ),
                cx,
            );
            return;
        }
        self.instance_operations
            .begin(folder.directory.clone(), InstanceOperation::Delete);
        let events = self.events.clone();
        let target = folder.clone();
        let deletion =
            cx.background_spawn(async move { target.target.delete(&target.paths, &events) });
        cx.spawn_in(window, async move |view, cx| {
            Self::apply_deletion(view, &folder, deletion.await, cx);
        })
        .detach();
        cx.notify();
    }

    fn apply_deletion(
        view: WeakEntity<Self>,
        folder: &InstanceFolder,
        result: Result<FolderRemoval, String>,
        cx: &mut AsyncWindowContext,
    ) {
        let _ = view.update_in(cx, |view, window, cx| {
            view.finish_deletion(folder, result, window, cx);
        });
    }

    fn finish_deletion(
        &mut self,
        folder: &InstanceFolder,
        result: Result<FolderRemoval, String>,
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
                let notification =
                    Notification::error(error).title(format!("Could not delete {name}"));
                return window.push_notification(notification, cx);
            }
        };
        self.launches.remove(&folder.directory);
        let message = match removal {
            FolderRemoval::Recycled => format!("Moved {name} to the recycle bin"),
            FolderRemoval::PermanentlyDeleted => format!("Permanently deleted {name}"),
        };
        self.activity.success(message);
    }
}

fn open_folder(folder: Option<InstanceFolder>, directory: &Path) -> io::Result<()> {
    if let Some(folder) = folder.filter(|folder| !folder.target.is_minecraft()) {
        return profile::open_folder(&folder.paths, &folder.directory, folder.target.id());
    }
    axlauncher_core::storage::open_folder(directory)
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
