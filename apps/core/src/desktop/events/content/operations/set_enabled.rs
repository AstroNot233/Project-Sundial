// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::Cache;
use axlauncher_state::profile::ContentFileError;

use super::super::SetEnabledOutcome;
use super::super::{
    ContentSelection,
    command::{ContentRequest, Report},
};
use super::{
    ContentInstance, ContentOperation, ContentWriter, DesktopContent, OperationError,
    OperationOutcome,
};

impl DesktopContent {
    /// Enables or disables an indexed mod using its filename counterpart.
    pub fn set_enabled(
        &self,
        instance: &ContentInstance,
        selection: ContentSelection,
        enabled: bool,
    ) -> Result<ContentOperation<SetEnabledOutcome>, OperationError> {
        self.submit(
            instance,
            ContentRequest::SetEnabled(selection, enabled),
            |report| match report {
                Report::SetEnabled(report) => Some(report),
                _ => None,
            },
        )
    }
}

impl ContentWriter {
    pub(in super::super) fn set_selected_enabled(
        &self,
        instance: &ContentInstance,
        selection: ContentSelection,
        enabled: bool,
    ) -> Result<(SetEnabledOutcome, OperationOutcome), OperationError> {
        instance
            .target()
            .map_err(|_| OperationError::InstanceChanged)?;
        let cache = instance.read_cache().map_err(|_| OperationError::Runtime)?;
        let outcome = self.set_enabled_one(instance, selection, &cache, enabled);
        let succeeded = usize::from(outcome == SetEnabledOutcome::Applied);
        Ok((
            outcome,
            OperationOutcome::Completed {
                succeeded,
                failed: 1 - succeeded,
            },
        ))
    }

    fn set_enabled_one(
        &self,
        instance: &ContentInstance,
        selection: ContentSelection,
        cache: &Cache,
        enabled: bool,
    ) -> SetEnabledOutcome {
        let Some(stamp) = selection.stamp(cache) else {
            return SetEnabledOutcome::Changed;
        };
        let _hold = match self.tasks.hold_mutation(instance.game_directory()) {
            Ok(hold) => hold,
            Err(OperationError::Running) => return SetEnabledOutcome::InUse,
            Err(error) => return SetEnabledOutcome::Failed(error.to_string()),
        };
        match instance
            .files(&self.data)
            .and_then(|files| files.set_enabled(&selection.relative_path, stamp, enabled))
        {
            Ok(()) => SetEnabledOutcome::Applied,
            Err(ContentFileError::Changed | ContentFileError::InstanceChanged) => {
                SetEnabledOutcome::Changed
            }
            Err(ContentFileError::InUse) => SetEnabledOutcome::InUse,
            Err(ContentFileError::TargetExists) => SetEnabledOutcome::TargetExists,
            Err(error) => SetEnabledOutcome::Failed(error.to_string()),
        }
    }
}
