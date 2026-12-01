// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::Cache;
use axlauncher_state::profile::{self, ContentFileError};

use super::super::SetEnabledOutcome;
use super::{
    ContentInstance, ContentOperation, ContentOperationKind, ContentSelection, DesktopContent,
    OperationError, OperationOutcome,
};

impl DesktopContent {
    /// Enables or disables an indexed mod using its filename counterpart.
    pub fn set_enabled(
        &self,
        instance: &ContentInstance,
        selection: ContentSelection,
        enabled: bool,
    ) -> Result<ContentOperation<SetEnabledOutcome>, OperationError> {
        self.operate(
            instance,
            ContentOperationKind::SetEnabled,
            move |content, instance| content.run_set_enabled(instance, selection, enabled),
        )
    }

    async fn run_set_enabled(
        self,
        instance: ContentInstance,
        selection: ContentSelection,
        enabled: bool,
    ) -> Result<(SetEnabledOutcome, OperationOutcome), OperationError> {
        tokio::task::spawn_blocking(move || {
            super::super::listing::read_profile(&instance)
                .map_err(|_| OperationError::InstanceChanged)?;
            let cache = Cache::read(instance.directory()).map_err(|_| OperationError::Runtime)?;
            let outcome = self.set_enabled_one(&instance, selection, &cache, enabled);
            let succeeded = usize::from(outcome == SetEnabledOutcome::Applied);
            Ok((
                outcome,
                OperationOutcome::Completed {
                    succeeded,
                    failed: 1 - succeeded,
                },
            ))
        })
        .await
        .map_err(|_| OperationError::Runtime)?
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
        let _hold = match self.tasks.hold_mutation(instance.directory()) {
            Ok(hold) => hold,
            Err(OperationError::Running) => return SetEnabledOutcome::InUse,
            Err(error) => return SetEnabledOutcome::Failed(error.to_string()),
        };
        match profile::set_content_enabled(
            &self.data,
            instance.directory(),
            &instance.id,
            &selection.relative_path,
            stamp,
            enabled,
        ) {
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
