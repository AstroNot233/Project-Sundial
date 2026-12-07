// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Checks rewritten portable Java paths before recording them.

use std::path::{Path, PathBuf};

use axlauncher_state::javas::{self, JavasError};
use axlauncher_storage::DataDir;

pub(in crate::desktop) fn relocate_portable(
    data: &DataDir,
    previous: &[PathBuf],
) -> Result<(), JavasError> {
    let java = super::inspector(data);
    let relocate = |path: &Path, major: Option<u32>| {
        let major = major?;
        previous.iter().rev().find_map(|origin| {
            let candidate = data.relocate_portable(path, origin)?;
            let runtime = java.inspect(&candidate)?;
            (runtime.major() == major).then(|| runtime.path().to_owned())
        })
    };
    javas::update(data, |saved| saved.relocate_paths(relocate))
}
