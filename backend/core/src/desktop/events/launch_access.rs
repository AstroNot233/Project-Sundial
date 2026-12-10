// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;

use super::{DesktopEvents, DirectoryHold, ReserveError};

impl DesktopEvents {
    pub(in crate::desktop) fn hold_launch_directory(
        &self,
        directory: &Path,
    ) -> Result<DirectoryHold, ReserveError> {
        self.content.hold_running(directory)
    }
}
