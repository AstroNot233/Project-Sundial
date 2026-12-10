// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{Cache, ContentPath};
use axlauncher_state::profile::{self, ContentFileError, ResourceKind};

use super::super::{ContentInstance, ContentSelection, SetEnabledOutcome};
use super::{ContentWriter, OperationError, OperationOutcome};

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
            Ok(()) => {
                rename_cache_row(instance, &selection.relative_path, enabled);
                SetEnabledOutcome::Applied
            }
            Err(ContentFileError::Changed | ContentFileError::InstanceChanged) => {
                SetEnabledOutcome::Changed
            }
            Err(ContentFileError::InUse) => SetEnabledOutcome::InUse,
            Err(ContentFileError::TargetExists) => SetEnabledOutcome::TargetExists,
            Err(error) => SetEnabledOutcome::Failed(error.to_string()),
        }
    }
}

/// Re-keys the toggled file's cache row instead of rescanning the instance.
///
/// The suffix rename keeps size and modification time, so its stamp and hash
/// stay valid. A failed write only costs the next refresh a rehash.
fn rename_cache_row(instance: &ContentInstance, relative_path: &str, enabled: bool) {
    let Some(state) = profile::toggle_state(ResourceKind::Mod, relative_path) else {
        return;
    };
    if state.enabled == enabled {
        return;
    }
    let (Ok(from), Ok(to)) = (
        ContentPath::new(relative_path.to_owned()),
        ContentPath::new(state.counterpart),
    ) else {
        return;
    };
    let result =
        instance.write_cache(|path| Cache::read(path)?.save_renamed(path, &from, to).map(drop));
    if let Err(error) = result {
        tracing::warn!(%error, "could not move the toggled content cache row");
    }
}
