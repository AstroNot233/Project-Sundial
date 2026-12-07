// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Checks rewritten portable Java paths before recording them.

use std::path::Path;

use axlauncher_state::javas::{self, JavasError};
use axlauncher_storage::DataDir;

pub(in crate::desktop) fn relocate_portable(
    data: &DataDir,
    previous: &Path,
) -> Result<(), JavasError> {
    let java = super::inspector(data);
    javas::update(data, |saved| {
        saved.relocate_paths(|path, major| {
            let major = major?;
            let candidate = data.relocate_portable(path, previous)?;
            let runtime = java.inspect(&candidate)?;
            (runtime.major() == major).then(|| runtime.path().to_owned())
        });
    })
}
