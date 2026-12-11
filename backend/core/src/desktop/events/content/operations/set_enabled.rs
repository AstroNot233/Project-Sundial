// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{Cache, ContentPath};
use axlauncher_state::profile::{self, ContentFileError, ResourceKind};

use super::super::{ContentInstance, ContentSelection, SetEnabledOutcome, round};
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
        let result = instance.files(&self.data).and_then(|files| {
            files.set_enabled(&selection.relative_path, stamp, enabled)?;
            let rekey = rename_cache_row(instance, &selection.relative_path, enabled);
            drop(files);
            Ok(rekey)
        });
        match result {
            Ok(Ok(true)) => SetEnabledOutcome::Applied,
            Ok(rekey) => recover_inventory(instance, rekey),
            Err(ContentFileError::Changed | ContentFileError::InstanceChanged) => {
                SetEnabledOutcome::Changed
            }
            Err(ContentFileError::InUse) => SetEnabledOutcome::InUse,
            Err(ContentFileError::TargetExists) => SetEnabledOutcome::TargetExists,
            Err(error) => SetEnabledOutcome::Failed(error.to_string()),
        }
    }
}

fn recover_inventory(
    instance: &ContentInstance,
    rekey: std::io::Result<bool>,
) -> SetEnabledOutcome {
    if let Err(error) = rekey {
        tracing::warn!(%error, "could not move the toggled content cache row");
    }
    match round::sync_inventory(instance) {
        Ok(()) => SetEnabledOutcome::Applied,
        Err(error) => SetEnabledOutcome::Failed(format!(
            "The mod was changed, but its local inventory could not be refreshed: {error}"
        )),
    }
}

/// Re-keys the toggled file's cache row instead of rescanning the instance.
///
/// The caller holds the content writer across the suffix rename and cache write.
fn rename_cache_row(
    instance: &ContentInstance,
    relative_path: &str,
    enabled: bool,
) -> std::io::Result<bool> {
    let Some(state) = profile::toggle_state(ResourceKind::Mod, relative_path) else {
        return Ok(false);
    };
    if state.enabled == enabled {
        return Ok(true);
    }
    let (Ok(from), Ok(to)) = (
        ContentPath::new(relative_path.to_owned()),
        ContentPath::new(state.counterpart),
    ) else {
        return Ok(false);
    };
    let path = instance.cache_path();
    Cache::read(&path)?.save_renamed(&path, &from, to)
}
