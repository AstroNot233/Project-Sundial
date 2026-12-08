// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{io, path::PathBuf};

use axlauncher_minecraft_instances::{FolderEdits, SettingChange, SidecarError};
use axlauncher_state::MinecraftRoot;
use axlauncher_storage::{FolderRemoval, GameDir};

use super::*;
use crate::desktop::instance_model::InstanceRoot;

pub(super) struct Target {
    root: MinecraftRoot,
    game: GameDir,
    folder: String,
    working_directory: PathBuf,
}

impl Target {
    pub(super) fn new(
        root: MinecraftRoot,
        game: GameDir,
        folder: String,
        working_directory: PathBuf,
    ) -> Self {
        Self {
            root,
            game,
            folder,
            working_directory,
        }
    }

    fn id(&self, folder: &str) -> InstanceId {
        InstanceKey::Minecraft {
            root: self.root.id(),
            folder: folder.to_owned(),
        }
        .id()
    }

    pub(super) fn event_id(&self) -> InstanceId {
        self.id(&self.folder)
    }

    fn directory(&self) -> PathBuf {
        self.game.versions().join(&self.folder)
    }

    pub(super) fn instances(&self, data: &DataDir, events: &DesktopEvents) -> DesktopInstances {
        DesktopInstances::bind(
            data.clone(),
            events,
            InstanceRoot::Minecraft(self.root.clone()),
        )
    }

    pub(super) fn check_scope(&self, data: &DataDir) -> Result<(), EditError> {
        let saved = state::locations::load_locations(data)
            .map_err(state::SettingsError::Locations)
            .map_err(EditError::Settings)?;
        if saved.minecraft_roots().any(|root| root == &self.root) {
            return Ok(());
        }
        Err(EditError::ChangedScope)
    }

    pub(super) fn set_heap(
        &self,
        data: &DataDir,
        events: &DesktopEvents,
        expected: Option<MaximumHeap>,
        memory: Option<MaximumHeap>,
        cancel: &EditCancellation,
    ) -> Result<Option<MaximumHeap>, EditError> {
        let instances = self.instances(data, events);
        let commits = instances
            .begin_change(CommitSelection::Preserve)
            .map_err(EditError::Admission)?;
        let edits = self.edits()?;
        if !cancel.0.begin_commit() {
            return Err(EditError::Cancelled);
        }
        edits
            .configure(SettingChange::Heap {
                expected,
                value: memory,
            })
            .map_err(|error| EditError::Native(error.into()))?;
        if memory != expected {
            commits.publish(Some(self.event_id()), InstanceChange::HeapChanged(memory));
        }
        Ok(memory)
    }

    pub(super) fn set_isolation(
        &self,
        data: &DataDir,
        events: &DesktopEvents,
        isolated: bool,
    ) -> Result<(), EditError> {
        let _released = events
            .release_content(&self.working_directory)
            .map_err(EditError::ContentBusy)?;
        let instances = self.instances(data, events);
        let commits = instances
            .begin_change(CommitSelection::Preserve)
            .map_err(EditError::Admission)?;
        let edits = self.edits()?;
        edits
            .configure(SettingChange::Isolation(isolated))
            .map_err(|error| match error {
                SidecarError::Linked => EditError::Linked,
                error => EditError::Native(error.into()),
            })?;
        commits.publish(
            Some(self.event_id()),
            InstanceChange::IsolationChanged(isolated),
        );
        Ok(())
    }

    pub(super) fn unlink_pack(
        &self,
        data: &DataDir,
        events: &DesktopEvents,
    ) -> Result<(), EditError> {
        let instances = self.instances(data, events);
        let commits = instances
            .begin_change(CommitSelection::Preserve)
            .map_err(EditError::Admission)?;
        let result = self.edits()?.unlink_pack();
        if matches!(result, Ok(true) | Err(SidecarError::PackLockCleanup(_))) {
            commits.publish(Some(self.event_id()), InstanceChange::PackUnlinked);
        }
        result
            .map(drop)
            .map_err(|error| EditError::Native(error.into()))
    }

    pub(super) fn rename(
        &self,
        data: &DataDir,
        events: &DesktopEvents,
        name: &str,
        cancel: &EditCancellation,
    ) -> Result<PathBuf, EditError> {
        let _released = events
            .release_content(&self.working_directory)
            .map_err(EditError::ContentBusy)?;
        let instances = self.instances(data, events);
        let commits = instances
            .begin_change(CommitSelection::MayChange)
            .map_err(EditError::Admission)?;
        let edits = self.edits()?;
        if !cancel.0.begin_commit() {
            return Err(EditError::Cancelled);
        }
        if name == self.folder {
            return Ok(self.directory());
        }
        let destination = self.rename_with_preference(data, &self.folder, &edits, name)?;
        commits.publish(
            Some(self.id(name)),
            InstanceChange::Renamed {
                display_name_changed: true,
                folder: Some(InstanceFolderMove::new(&self.directory(), &destination)),
            },
        );
        Ok(destination)
    }

    fn rename_with_preference(
        &self,
        data: &DataDir,
        from: &str,
        edits: &FolderEdits<'_>,
        to: &str,
    ) -> Result<PathBuf, EditError> {
        let saved = state::javas::load(data).map_err(EditError::Java)?;
        let id = self.root.id();
        if saved.minecraft_preference(id, from).is_none()
            && saved.minecraft_preference(id, to).is_none()
        {
            return edits.rename(to).map_err(EditError::Native);
        }
        let (previous, replaced) = state::javas::update(data, |saved| {
            let previous = saved.minecraft_preference(id, from).map(Path::to_owned);
            let replaced = saved.minecraft_preference(id, to).map(Path::to_owned);
            saved.set_minecraft_preference(id, to, previous.clone());
            saved.set_minecraft_preference(id, from, None);
            (previous, replaced)
        })
        .map_err(EditError::Java)?;
        let error = match edits.rename(to) {
            Ok(destination) => return Ok(destination),
            Err(error) => error,
        };
        let restored = state::javas::update(data, |saved| {
            saved.set_minecraft_preference(id, from, previous);
            saved.set_minecraft_preference(id, to, replaced);
        });
        Err(EditError::Native(match restored {
            Ok(()) => error,
            Err(rollback) => io::Error::other(format!(
                "{error} Could not restore the Java preference: {rollback}"
            )),
        }))
    }

    pub(super) fn remove(
        &self,
        data: &DataDir,
        events: &DesktopEvents,
    ) -> Result<FolderRemoval, EditError> {
        let _released = events
            .release_content(&self.working_directory)
            .map_err(EditError::ContentBusy)?;
        let instances = self.instances(data, events);
        let commits = instances
            .begin_change(CommitSelection::MayChange)
            .map_err(EditError::Admission)?;
        let edits = self.edits()?;
        let removed = self.remove_with_preference(data, &edits)?;
        commits.publish(
            Some(self.event_id()),
            InstanceChange::Removed(removed.into()),
        );
        Ok(removed)
    }

    fn remove_with_preference(
        &self,
        data: &DataDir,
        edits: &FolderEdits<'_>,
    ) -> Result<FolderRemoval, EditError> {
        let saved = state::javas::load(data).map_err(EditError::Java)?;
        if saved
            .minecraft_preference(self.root.id(), &self.folder)
            .is_none()
        {
            return edits.remove().map_err(EditError::Native);
        }
        let previous = state::javas::update(data, |saved| {
            let previous = saved
                .minecraft_preference(self.root.id(), &self.folder)
                .map(Path::to_owned);
            saved.set_minecraft_preference(self.root.id(), &self.folder, None);
            previous
        })
        .map_err(EditError::Java)?;
        let error = match edits.remove() {
            Ok(removed) => return Ok(removed),
            Err(error) => error,
        };
        let restored = state::javas::update(data, |saved| {
            saved.set_minecraft_preference(self.root.id(), &self.folder, previous);
        });
        Err(EditError::Native(match restored {
            Ok(()) => error,
            Err(rollback) => io::Error::other(format!(
                "{error} Could not restore the Java preference: {rollback}"
            )),
        }))
    }

    fn edits(&self) -> Result<FolderEdits<'_>, EditError> {
        FolderEdits::new(&self.game, &self.folder).map_err(EditError::Native)
    }
}
