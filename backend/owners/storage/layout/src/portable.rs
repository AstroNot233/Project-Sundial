// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};

/// Moves an absolute path from one workspace prefix to another.
pub fn rebase(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    path.strip_prefix(from)
        .ok()
        .map(|relative| to.join(relative))
}

pub(crate) fn relocate(path: &Path, previous: &Path, current: &Path) -> Option<PathBuf> {
    if let Some(path) = rebase(path, previous, current) {
        return Some(path);
    }
    #[cfg(windows)]
    return replace_drive(path, previous, current);
    #[cfg(not(windows))]
    None
}

#[cfg(windows)]
fn replace_drive(path: &Path, previous: &Path, current: &Path) -> Option<PathBuf> {
    let (old_drive, _) = drive(previous)?;
    let (new_drive, _) = drive(current)?;
    let (drive, relative) = drive(path)?;
    (drive == old_drive && new_drive != old_drive).then(|| {
        let root = PathBuf::from(format!("{}:\\", char::from(new_drive)));
        root.join(relative)
    })
}

#[cfg(windows)]
fn drive(path: &Path) -> Option<(u8, &Path)> {
    use std::path::{Component, Prefix};

    let mut components = path.components();
    let Component::Prefix(prefix) = components.next()? else {
        return None;
    };
    let (Prefix::Disk(drive) | Prefix::VerbatimDisk(drive)) = prefix.kind() else {
        return None;
    };
    (components.next() == Some(Component::RootDir))
        .then(|| (drive.to_ascii_uppercase(), components.as_path()))
}
