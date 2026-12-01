// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::Cache;
use axlauncher_state::profile::{self, ContentFileError};

use super::{
    ContentInstance, ContentOperation, ContentOperationKind, ContentRemoval, ContentSelection,
    DesktopContent, OperationError, OperationOutcome, RemovedContent,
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
        self.operate(
            instance,
            ContentOperationKind::Remove,
            move |content, instance| content.run_removal(instance, items, removal),
        )
    }

    async fn run_removal(
        self,
        instance: ContentInstance,
        items: Vec<ContentSelection>,
        removal: ContentRemoval,
    ) -> Result<(RemovalReport, OperationOutcome), OperationError> {
        tokio::task::spawn_blocking(move || self.remove_selected(&instance, items, removal))
            .await
            .map_err(|_| OperationError::Runtime)?
    }

    fn remove_selected(
        &self,
        instance: &ContentInstance,
        selections: Vec<ContentSelection>,
        removal: ContentRemoval,
    ) -> Result<(RemovalReport, OperationOutcome), OperationError> {
        super::super::listing::read_profile(instance)
            .map_err(|_| OperationError::InstanceChanged)?;
        let cache = Cache::read(instance.directory()).map_err(|_| OperationError::Runtime)?;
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
        let _hold = match self.tasks.hold_mutation(instance.directory()) {
            Ok(hold) => hold,
            Err(OperationError::Running) => return RemovalOutcome::InUse,
            Err(error) => return RemovalOutcome::Failed(error.to_string()),
        };
        match profile::remove_content(
            &self.data,
            instance.directory(),
            &instance.id,
            &selection.relative_path,
            stamp,
            removal,
        ) {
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
