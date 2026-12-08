// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;

use super::{
    InstallStatus, Profile,
    update::{ProfileUpdateError, update},
};

/// The newly installed version belongs to the current profile on disk.
pub fn mark_installed(directory: &Path, version_id: &str) -> Result<(), ProfileUpdateError> {
    update(directory, |profile| {
        if !profile.set_ready(version_id) {
            return Err(ProfileUpdateError::MissingGame(directory.to_path_buf()));
        }
        Ok(())
    })?
    .ok_or_else(|| ProfileUpdateError::MissingProfile(directory.to_path_buf()))?;
    Ok(())
}

impl Profile {
    pub(super) fn set_ready(&mut self, version_id: &str) -> bool {
        let Some(game) = self.game.as_mut() else {
            return false;
        };
        game.version_id = Some(version_id.to_owned());
        self.install.status = InstallStatus::Ready;
        true
    }

    fn set_failed(&mut self) {
        self.install.status = InstallStatus::Failed;
    }
}

/// A failed attempt leaves the last installed version ID in place.
pub fn mark_failed(directory: &Path) -> Result<(), ProfileUpdateError> {
    update(directory, |profile| {
        profile.set_failed();
        Ok(())
    })?;
    Ok(())
}
