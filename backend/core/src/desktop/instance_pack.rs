// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;

use axlauncher_state::profile::{self, ProfileUpdateError};
use axlauncher_storage::DataPath;

use super::{
    instance_model::InstanceId,
    instances::{CommitSelection, DesktopInstances, InstanceChange, InstanceWriteError},
};

impl DesktopInstances {
    /// Removes the pack association and broadcasts the resulting profile snapshot.
    pub fn unlink_pack(
        &self,
        directory: &Path,
        id: &str,
    ) -> Result<(), InstanceWriteError<ProfileUpdateError>> {
        let changed =
            || InstanceWriteError::Write(ProfileUpdateError::ChangedProfile(directory.to_owned()));
        let instance = InstanceId::from_profile(id).ok_or_else(changed)?;
        if directory.parent() != Some(self.data.path(DataPath::Profiles)) {
            return Err(changed());
        }
        let commits = self.begin_change(CommitSelection::Preserve)?;
        let result = profile::unlink_pack(directory, id, || true);
        if matches!(
            result,
            Ok(_) | Err(ProfileUpdateError::PackLockCleanup { .. })
        ) {
            commits.publish_in_place(directory, instance, InstanceChange::PackUnlinked);
        }
        result.map(drop).map_err(InstanceWriteError::Write)
    }
}
