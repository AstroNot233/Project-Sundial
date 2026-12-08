// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::AtomicBool;

use cap_fs_ext::DirExt;
use cap_std::{ambient_authority, fs::Dir};

use super::check_cancelled;
use crate::instance_folders::{FileStamp, file_stamp};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelocationPhase {
    Scanning,
    Copying,
    Verifying,
    Publishing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelocationProgress {
    pub phase: RelocationPhase,
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Entry {
    Directory,
    File(FileStamp),
    Link(PathBuf),
}

#[derive(Debug, Default)]
pub(super) struct Snapshot {
    pub(super) entries: BTreeMap<PathBuf, Entry>,
    files: u64,
    bytes: u64,
}

impl Snapshot {
    pub(super) fn read(
        root: &Path,
        progress: &mut impl FnMut(RelocationProgress),
        cancel: &AtomicBool,
    ) -> io::Result<Self> {
        let (parent, name) = root_parts(root)?;
        let root = Dir::open_ambient_dir(parent, ambient_authority())?.open_dir_nofollow(name)?;
        let mut folders = vec![(PathBuf::new(), root)];
        let mut snapshot = Self::default();
        while let Some((relative, directory)) = folders.pop() {
            scan_directory(
                relative,
                directory,
                &mut folders,
                &mut snapshot,
                progress,
                cancel,
            )?;
        }
        progress(snapshot.progress(RelocationPhase::Scanning, snapshot.files, snapshot.bytes));
        Ok(snapshot)
    }

    pub(super) fn files(&self) -> u64 {
        self.files
    }
    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }

    pub(super) fn progress(
        &self,
        phase: RelocationPhase,
        files_done: u64,
        bytes_done: u64,
    ) -> RelocationProgress {
        RelocationProgress {
            phase,
            files_done,
            files_total: self.files,
            bytes_done,
            bytes_total: self.bytes,
        }
    }

    pub(super) fn same_source(&self, other: &Self) -> bool {
        self.entries == other.entries
    }

    pub(super) fn covered_by(&self, other: &Self) -> bool {
        self.entries
            .iter()
            .all(|(path, entry)| match (entry, other.entries.get(path)) {
                (Entry::File(source), Some(Entry::File(copied))) => source.size == copied.size,
                (source, Some(copied)) => source == copied,
                (_, None) => false,
            })
    }
}

fn scan_directory(
    relative: PathBuf,
    directory: Dir,
    folders: &mut Vec<(PathBuf, Dir)>,
    snapshot: &mut Snapshot,
    progress: &mut impl FnMut(RelocationProgress),
    cancel: &AtomicBool,
) -> io::Result<()> {
    check_cancelled(cancel)?;
    for entry in directory.entries()? {
        check_cancelled(cancel)?;
        let entry = entry?;
        let name = entry.file_name();
        let path = relative.join(&name);
        let metadata = directory.symlink_metadata(&name)?;
        let kind = metadata.file_type();
        if skipped(&relative, &name, &kind) {
            continue;
        }
        if kind.is_dir() {
            let child = directory.open_dir_nofollow(&name)?;
            folders.push((path.clone(), child));
            snapshot.entries.insert(path, Entry::Directory);
        } else if kind.is_symlink() {
            let target = directory.read_link(&name)?;
            validate_link_target(path.parent().unwrap_or(Path::new("")), &target)?;
            snapshot.entries.insert(path, Entry::Link(target));
        } else if kind.is_file() {
            let stamp = file_stamp(&metadata)?;
            let length = stamp.size;
            snapshot.files += 1;
            snapshot.bytes += length;
            snapshot.entries.insert(path, Entry::File(stamp));
            progress(RelocationProgress {
                phase: RelocationPhase::Scanning,
                files_done: snapshot.files,
                files_total: 0,
                bytes_done: snapshot.bytes,
                bytes_total: 0,
            });
        } else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "The workspace contains an unsupported filesystem entry: {}",
                    path.display()
                ),
            ));
        }
    }
    Ok(())
}

fn skipped(parent: &Path, name: &std::ffi::OsStr, kind: &cap_std::fs::FileType) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    if parent == Path::new("profiles") {
        // A profile restored from trash can still have its .staging-* holding name.
        return kind.is_file()
            && (profile_lock_name(name)
                || (name.starts_with(".staging-") && name.ends_with(".move-lock")));
    }
    kind.is_file() && parent == Path::new("meta") && name == ".install.lock"
}

fn profile_lock_name(name: &str) -> bool {
    name.strip_prefix(axlauncher_storage_layout::PROFILE_LOCK_PREFIX)
        .is_some_and(|digest| {
            digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
}

fn validate_link_target(parent: &Path, target: &Path) -> io::Result<()> {
    if target.is_absolute() {
        return Err(unsafe_link(target));
    }
    let mut depth = parent
        .components()
        .filter(|component| matches!(component, Component::Normal(_)))
        .count() as i64;
    for component in target.components() {
        match component {
            Component::Normal(_) => depth += 1,
            Component::CurDir => (),
            Component::ParentDir if depth > 0 => depth -= 1,
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(unsafe_link(target));
            }
        }
    }
    Ok(())
}

fn unsafe_link(target: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "The workspace contains a link that leaves its root: {}",
            target.display()
        ),
    )
}

fn root_parts(root: &Path) -> io::Result<(&Path, &std::ffi::OsStr)> {
    let parent = root.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let name = root.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    Ok((parent, name))
}
