// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#[cfg(windows)]
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path};
use std::sync::atomic::AtomicBool;

use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, OpenOptions};

use super::check_cancelled;
use super::scan::{Entry, RelocationPhase, RelocationProgress, Snapshot};
use crate::instance_folders::{file_stamp, portable_file_permissions};

pub(super) fn copy(
    source: &Path,
    destination: &Path,
    snapshot: &Snapshot,
    progress: &mut impl FnMut(RelocationProgress),
    cancel: &AtomicBool,
) -> io::Result<()> {
    let source_path = source.to_owned();
    let source = open_root(source)?;
    let destination = Dir::open_ambient_dir(destination, cap_std::ambient_authority())?;
    create_directories(&destination, snapshot)?;
    let mut files_done = 0;
    let mut bytes_done = 0;
    progress(snapshot.progress(RelocationPhase::Copying, files_done, bytes_done));
    for (path, entry) in &snapshot.entries {
        check_cancelled(cancel)?;
        let report_bytes = |count| {
            bytes_done += count;
            progress(snapshot.progress(RelocationPhase::Copying, files_done, bytes_done));
        };
        match entry {
            Entry::File(_) => {
                copy_file(&source, &destination, path, entry, report_bytes, cancel)?;
                files_done += 1;
            }
            Entry::Link(target) => create_link(&source_path, &destination, path, target)?,
            Entry::Directory => (),
        }
        progress(snapshot.progress(RelocationPhase::Copying, files_done, bytes_done));
    }
    Ok(())
}

fn create_directories(destination: &Dir, snapshot: &Snapshot) -> io::Result<()> {
    for (path, entry) in &snapshot.entries {
        if matches!(entry, Entry::Directory) {
            destination.create_dir_all(path)?;
        }
    }
    Ok(())
}

fn copy_file(
    source: &Dir,
    destination: &Dir,
    path: &Path,
    entry: &Entry,
    report_bytes: impl FnMut(u64),
    cancel: &AtomicBool,
) -> io::Result<()> {
    let (source_parent, name) = directory_and_name(source, path)?;
    let (destination_parent, destination_name) = directory_and_name(destination, path)?;
    let mut read = OpenOptions::new();
    read.read(true).follow(FollowSymlinks::No);
    let mut input = source_parent.open_with(name, &read)?;
    let metadata = input.metadata()?;
    if !metadata.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let before = file_stamp(&metadata)?;
    if entry != &Entry::File(before) {
        return Err(io::Error::other(format!(
            "The workspace file changed before copying: {}",
            path.display()
        )));
    }
    let mut write = OpenOptions::new();
    write.write(true).create_new(true);
    let mut output = destination_parent.open_with(destination_name, &write)?;
    let copied = copy_chunks(&mut input, &mut output, report_bytes, cancel)?;
    let after = file_stamp(&input.metadata()?)?;
    if before != after || copied != before.size {
        return Err(io::Error::other(format!(
            "The workspace file changed while copying: {}",
            path.display()
        )));
    }
    output.set_permissions(portable_file_permissions(metadata.permissions()))?;
    output.sync_all()
}

pub(super) fn verify_files(
    source: &Path,
    destination: &Path,
    snapshot: &Snapshot,
    cancel: &AtomicBool,
) -> io::Result<()> {
    let source = open_root(source)?;
    let destination = open_root(destination)?;
    for (path, entry) in &snapshot.entries {
        check_cancelled(cancel)?;
        let Entry::File(stamp) = entry else {
            continue;
        };
        let mut input = open_file(&source, path)?;
        let mut output = open_file(&destination, path)?;
        if !same_bytes(&mut input, &mut output, stamp.size, cancel)? {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("The workspace copy differs at {}.", path.display()),
            ));
        }
    }
    Ok(())
}

fn open_file(root: &Dir, path: &Path) -> io::Result<cap_std::fs::File> {
    let (parent, name) = directory_and_name(root, path)?;
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    let file = parent.open_with(name, &options)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

fn same_bytes(
    source: &mut impl Read,
    destination: &mut impl Read,
    mut remaining: u64,
    cancel: &AtomicBool,
) -> io::Result<bool> {
    let mut left = [0; COPY_CHUNK_BYTES];
    let mut right = [0; COPY_CHUNK_BYTES];
    while remaining > 0 {
        check_cancelled(cancel)?;
        let count = remaining.min(COPY_CHUNK_BYTES as u64) as usize;
        source.read_exact(&mut left[..count])?;
        destination.read_exact(&mut right[..count])?;
        if left[..count] != right[..count] {
            return Ok(false);
        }
        remaining -= count as u64;
    }
    Ok(source.read(&mut left[..1])? == 0 && destination.read(&mut right[..1])? == 0)
}

const COPY_CHUNK_BYTES: usize = 64 * 1024;

fn copy_chunks(
    input: &mut impl Read,
    output: &mut impl Write,
    mut report_bytes: impl FnMut(u64),
    cancel: &AtomicBool,
) -> io::Result<u64> {
    let mut bytes = 0;
    let mut buffer = [0; COPY_CHUNK_BYTES];
    loop {
        check_cancelled(cancel)?;
        let count = input.read(&mut buffer)?;
        if count == 0 {
            return Ok(bytes);
        }
        output.write_all(&buffer[..count])?;
        bytes += count as u64;
        report_bytes(count as u64);
    }
}

fn create_link(
    source_root: &Path,
    destination: &Dir,
    path: &Path,
    target: &Path,
) -> io::Result<()> {
    let (destination_parent, name) = directory_and_name(destination, path)?;
    #[cfg(not(windows))]
    {
        let _ = source_root;
        destination_parent.symlink_contents(target, name)
    }
    #[cfg(windows)]
    {
        let source_root = dunce::canonicalize(source_root)?;
        let target_path = source_root
            .join(path.parent().unwrap_or(Path::new("")))
            .join(target);
        let resolved = dunce::canonicalize(&target_path)?;
        if !resolved.starts_with(&source_root) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "A workspace link resolves outside its root.",
            ));
        }
        let metadata = fs::metadata(resolved)?;
        if metadata.is_dir() {
            destination_parent.symlink_dir(target, name)
        } else {
            destination_parent.symlink_file(target, name)
        }
    }
}

fn directory_and_name<'a>(root: &Dir, path: &'a Path) -> io::Result<(Dir, &'a std::ffi::OsStr)> {
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut directory = root.try_clone()?;
    for component in parent.components() {
        let Component::Normal(name) = component else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        directory = directory.open_dir_nofollow(name)?;
    }
    Ok((directory, name))
}

fn open_root(path: &Path) -> io::Result<Dir> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    Dir::open_ambient_dir(parent, cap_std::ambient_authority())?.open_dir_nofollow(name)
}
