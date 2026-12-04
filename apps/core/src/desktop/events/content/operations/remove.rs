// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::Cache;
use axlauncher_state::profile::ContentFileError;

use super::super::{
    ContentSelection,
    command::{ContentRequest, Report},
};
use super::{
    ContentInstance, ContentOperation, ContentRemoval, ContentWriter, DesktopContent,
    OperationError, OperationOutcome, RemovedContent,
};

#[derive(Debug, PartialEq, Eq)]
pub enum RemovalOutcome {
    Removed(RemovedContent),
    RecycleUnsupported,
    InUse,
    Changed,
    Failed(String),
}

#[derive(Debug, PartialEq, Eq)]
pub struct RemovalItem {
    pub relative_path: String,
    pub outcome: RemovalOutcome,
}

#[derive(Debug, PartialEq, Eq)]
pub struct RemovalReport {
    pub items: Vec<RemovalItem>,
}

impl DesktopContent {
    pub fn remove(
        &self,
        instance: &ContentInstance,
        items: Vec<ContentSelection>,
        removal: ContentRemoval,
    ) -> Result<ContentOperation<RemovalReport>, OperationError> {
        self.submit(
            instance,
            ContentRequest::Remove(items, removal),
            |report| match report {
                Report::Remove(report) => Some(report),
                _ => None,
            },
        )
    }
}

impl ContentWriter {
    pub(in super::super) fn remove_selected(
        &self,
        instance: &ContentInstance,
        selections: Vec<ContentSelection>,
        removal: ContentRemoval,
    ) -> Result<(RemovalReport, OperationOutcome), OperationError> {
        instance
            .target()
            .map_err(|_| OperationError::InstanceChanged)?;
        let cache = instance.read_cache().map_err(|_| OperationError::Runtime)?;
        let mut succeeded = 0;
        let mut items = Vec::with_capacity(selections.len());
        for selection in selections {
            let outcome = self.remove_one(instance, &cache, &selection, removal);
            succeeded += usize::from(matches!(outcome, RemovalOutcome::Removed(_)));
            items.push(RemovalItem {
                relative_path: selection.relative_path,
                outcome,
            });
        }
        let failed = items.len() - succeeded;
        Ok((
            RemovalReport { items },
            OperationOutcome::Completed { succeeded, failed },
        ))
    }

    fn remove_one(
        &self,
        instance: &ContentInstance,
        cache: &Cache,
        selection: &ContentSelection,
        removal: ContentRemoval,
    ) -> RemovalOutcome {
        let Some(stamp) = selection.stamp(cache) else {
            return RemovalOutcome::Changed;
        };
        let _hold = match self.tasks.hold_mutation(instance.game_directory()) {
            Ok(hold) => hold,
            Err(OperationError::Running) => return RemovalOutcome::InUse,
            Err(error) => return RemovalOutcome::Failed(error.to_string()),
        };
        match instance
            .files(&self.data)
            .and_then(|files| files.remove(&selection.relative_path, stamp, removal))
        {
            Ok(removed) => RemovalOutcome::Removed(removed),
            Err(ContentFileError::RecycleUnsupported) => RemovalOutcome::RecycleUnsupported,
            Err(ContentFileError::InUse) => RemovalOutcome::InUse,
            Err(ContentFileError::Changed | ContentFileError::InstanceChanged) => {
                RemovalOutcome::Changed
            }
            Err(error) => RemovalOutcome::Failed(error.to_string()),
        }
    }
}

#[cfg(test)]
#[path = "../../../../../../../tests/apps/core/src/desktop/events/content/operations/remove.rs"]
mod tests;
