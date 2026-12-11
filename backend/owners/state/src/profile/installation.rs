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

/// Records an installation only if the profile still requests the same game.
pub fn mark_installed_if_current(
    directory: &Path,
    expected: &Profile,
    version: &str,
) -> Result<(), ProfileUpdateError> {
    update(directory, |profile| {
        profile.record_install_if_current(directory, expected, version)
    })?
    .ok_or_else(|| ProfileUpdateError::MissingProfile(directory.to_owned()))?;
    Ok(())
}

impl Profile {
    fn record_install_if_current(
        &mut self,
        directory: &Path,
        expected: &Self,
        version: &str,
    ) -> Result<(), ProfileUpdateError> {
        if self.id() != expected.id() {
            return Err(ProfileUpdateError::ChangedProfile(directory.to_owned()));
        }
        if self.game != expected.game {
            return Err(ProfileUpdateError::ChangedField(directory.to_owned()));
        }
        if !self.set_ready(version) {
            return Err(ProfileUpdateError::MissingGame(directory.to_owned()));
        }
        Ok(())
    }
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
