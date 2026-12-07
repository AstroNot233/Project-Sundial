// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};

/// Rebases a path while preserving its suffix below a workspace root.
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

/// Whether a directory entry can be traversed without following a link.
pub fn is_real_directory(metadata: &std::fs::Metadata) -> bool {
    metadata.is_dir() && !is_reparse_point(metadata)
}

#[cfg(windows)]
pub fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
pub fn is_reparse_point(_: &std::fs::Metadata) -> bool {
    false
}
