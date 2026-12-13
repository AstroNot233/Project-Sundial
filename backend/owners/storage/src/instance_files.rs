// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::fs::{Dir, OpenOptions};

use std::{
    ffi::OsString,
    fs, io,
    path::{Component, Path, PathBuf},
};

use crate::{AtomicFile, ManagedFile, is_real_directory, move_file};

/// File operations relative to a validated instance directory.
pub struct InstanceFiles<'a>(&'a Path);

/// The kind of existing entry that prevents a pack file from being placed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstanceFileBlocker {
    Ancestor(String),
    Directory(Vec<String>),
}

impl<'a> InstanceFiles<'a> {
    pub fn new(directory: &'a Path) -> Self {
        Self(directory)
    }

    /// Reads a regular file without traversing links in the instance.
    pub fn read(&self, path: &str) -> io::Result<Option<PathBuf>> {
        let file = pack_file(self.0, path, false)?;
        Ok(optional_file(&file)?.then_some(file))
    }

    /// Finds an existing file ancestor or inventories a directory occupying the path.
    pub fn blocker(&self, path: &str) -> io::Result<Option<InstanceFileBlocker>> {
        if !valid_relative(path) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        ensure_directory(self.0, false)?;
        if let Some(blocker) = first_blocker(self.0, path)? {
            return Ok(Some(blocker));
        }
        let absolute = self.0.join(path);
        match fs::symlink_metadata(&absolute) {
            Ok(data) if is_real_directory(&data) => directory_files(self.0, absolute)
                .map(InstanceFileBlocker::Directory)
                .map(Some),
            Ok(data) if regular(&data) => Ok(None),
            Ok(_) => Err(io::ErrorKind::InvalidInput.into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Removes an empty tree from a staged instance after approved files have been removed.
    pub fn remove_empty_tree(&self, path: &str) -> io::Result<()> {
        let directory = pack_file(self.0, path, false)?;
        ensure_directory(&directory, false)?;
        remove_empty_tree(directory)
    }

    /// Copies a verified file to a vacant path on the instance's filesystem.
    pub fn install(&self, path: &str, verified: &Path) -> io::Result<()> {
        let destination = pack_file(self.0, path, true)?;
        write_verified(verified, &destination, false)
    }

    /// Promotes verified bytes and removes the previous filename if it changed.
    pub fn replace(&self, previous: &str, next: &str, verified: &Path) -> io::Result<()> {
        let previous = pack_file(self.0, previous, false)?;
        require_file(&previous)?;
        let destination = pack_file(self.0, next, true)?;
        let same_path = previous == destination;
        write_verified(verified, &destination, same_path)?;
        if !same_path {
            fs::remove_file(previous)?;
        }
        Ok(())
    }

    /// Removes an existing regular file from the instance.
    pub fn remove(&self, path: &str) -> io::Result<()> {
        let file = pack_file(self.0, path, false)?;
        require_file(&file)?;
        fs::remove_file(file)
    }

    /// Moves a displaced file into an instance's pack backup directory.
    pub fn backup(&self, path: &str, release: &str) -> io::Result<()> {
        let file = pack_file(self.0, path, false)?;
        require_file(&file)?;
        let directory = ManagedFile::InstancePackBackup.path(self.0);
        ensure_directory(&directory, true)?;
        let relative = format!("{release}/{path}");
        let backup = pack_file(&directory, &relative, true)?;
        move_file(&file, &backup)
    }

    /// Moves a regular file to a vacant relative path within the instance.
    pub fn rename(&self, previous: &str, next: &str) -> io::Result<()> {
        let previous = pack_file(self.0, previous, false)?;
        require_file(&previous)?;
        let next = pack_file(self.0, next, true)?;
        move_file(&previous, &next)
    }
}

fn first_blocker(root: &Path, path: &str) -> io::Result<Option<InstanceFileBlocker>> {
    for (end, _) in path.match_indices('/') {
        if let Some(blocker) = file_ancestor(root, &path[..end])? {
            return Ok(Some(blocker));
        }
    }
    Ok(None)
}

fn file_ancestor(root: &Path, relative: &str) -> io::Result<Option<InstanceFileBlocker>> {
    match fs::symlink_metadata(root.join(relative)) {
        Ok(data) if regular(&data) => Ok(Some(InstanceFileBlocker::Ancestor(relative.to_owned()))),
        Ok(data) if is_real_directory(&data) => Ok(None),
        Ok(_) => Err(io::ErrorKind::InvalidInput.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn write_verified(verified: &Path, destination: &Path, replace: bool) -> io::Result<()> {
    require_file(verified)?;
    let mut source = fs::File::open(verified)?;
    let mut file = AtomicFile::new(destination)?;
    io::copy(&mut source, file.file())?;
    if replace {
        file.commit(destination)
    } else {
        file.commit_new(destination)
    }
}

fn pack_file(root: &Path, path: &str, create: bool) -> io::Result<PathBuf> {
    if !valid_relative(path) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut segments = path.split('/').peekable();
    let mut directory = root.to_owned();
    ensure_directory(&directory, false)?;
    while let Some(segment) = segments.next() {
        directory.push(segment);
        if segments.peek().is_none() {
            return Ok(directory);
        }
        if !ensure_directory(&directory, create)? {
            return Ok(root.join(path));
        }
    }
    Err(io::ErrorKind::InvalidInput.into())
}

fn valid_relative(path: &str) -> bool {
    !path.contains(['\\', ':'])
        && !path
            .split('/')
            .any(|segment| matches!(segment, "" | "." | "..") || segment.ends_with(['.', ' ']))
}

fn directory_files(root: &Path, directory: PathBuf) -> io::Result<Vec<String>> {
    let mut result = Vec::new();
    let mut pending = vec![directory];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory)? {
            collect_entry(root, entry?.path(), &mut pending, &mut result)?;
        }
    }
    result.sort_unstable();
    Ok(result)
}

fn collect_entry(
    root: &Path,
    path: PathBuf,
    pending: &mut Vec<PathBuf>,
    files: &mut Vec<String>,
) -> io::Result<()> {
    let metadata = path.symlink_metadata()?;
    if is_real_directory(&metadata) {
        pending.push(path);
        return Ok(());
    }
    if !regular(&metadata) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let relative = path.strip_prefix(root).map_err(io::Error::other)?;
    let relative = relative.to_str().ok_or(io::ErrorKind::InvalidData)?;
    files.push(relative.replace(std::path::MAIN_SEPARATOR, "/"));
    Ok(())
}

fn remove_empty_tree(directory: PathBuf) -> io::Result<()> {
    let mut pending = vec![directory];
    let mut directories = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory)? {
            let path = entry?.path();
            ensure_directory(&path, false)?;
            pending.push(path);
        }
        directories.push(directory);
    }
    directories.into_iter().rev().try_for_each(fs::remove_dir)
}

fn regular(metadata: &fs::Metadata) -> bool {
    metadata.is_file() && !axlauncher_storage_layout::portable::is_reparse_point(metadata)
}

fn ensure_directory(path: &Path, create: bool) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(metadata) if is_real_directory(&metadata) => Ok(true),
        Ok(_) => Err(io::ErrorKind::InvalidInput.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound && create => {
            fs::create_dir(path).map(|()| true)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn require_file(path: &Path) -> io::Result<()> {
    optional_file(path)?
        .then_some(())
        .ok_or_else(|| io::ErrorKind::NotFound.into())
}

fn optional_file(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(metadata) if regular(&metadata) => Ok(true),
        Ok(_) => Err(io::ErrorKind::InvalidInput.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Pins a diagnostic directory and opens only singly linked regular files below it.
pub struct DiagnosticDirectory(Dir);

impl DiagnosticDirectory {
    pub fn open(path: &Path) -> io::Result<Self> {
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let parent = Dir::open_ambient_dir(parent, cap_std::ambient_authority())?;
        open_diagnostic_directory(&parent, name).map(Self)
    }

    pub fn directory(&self, path: &Path) -> io::Result<Self> {
        if !path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut directory = self.0.try_clone()?;
        for component in path.components() {
            directory = open_diagnostic_directory(&directory, component.as_os_str())?;
        }
        Ok(Self(directory))
    }

    pub fn names(&self) -> io::Result<impl Iterator<Item = io::Result<OsString>>> {
        Ok(self
            .0
            .entries()?
            .map(|entry| entry.map(|entry| entry.file_name())))
    }

    pub fn file(&self, path: &Path) -> io::Result<fs::File> {
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        if cfg!(windows) && name.as_encoded_bytes().contains(&b':') {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let directory = self.directory(parent)?;
        let mut options = OpenOptions::new();
        options.read(true).follow(FollowSymlinks::No);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            use cap_std::fs::OpenOptionsExt;
            options.custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32);
        }
        let file = directory.0.open_with(name, &options)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.nlink() != 1 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let file = file.into_std();
        if axlauncher_storage_layout::portable::is_reparse_point(&file.metadata()?) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(file)
    }

    /// Every regular file below the directory, by slash-separated relative name.
    pub fn walk(&self) -> io::Result<InstanceTree> {
        let mut tree = InstanceTree::default();
        self.walk_into("", 0, &mut tree)?;
        tree.files
            .sort_unstable_by(|left, right| left.path.cmp(&right.path));
        Ok(tree)
    }

    fn walk_into(&self, prefix: &str, depth: usize, tree: &mut InstanceTree) -> io::Result<()> {
        for name in self.names()? {
            self.walk_entry(name?, prefix, depth, tree)?;
        }
        Ok(())
    }

    fn walk_entry(
        &self,
        name: OsString,
        prefix: &str,
        depth: usize,
        tree: &mut InstanceTree,
    ) -> io::Result<()> {
        let Some(text) = portable_name(&name, depth) else {
            tree.skipped += 1;
            return Ok(());
        };
        let relative = join_segment(prefix, text);
        match self.directory(Path::new(text)) {
            Ok(child) => child.walk_into(&relative, depth + 1, tree),
            Err(_) => {
                record_file(self, text, &relative, tree);
                Ok(())
            }
        }
    }
}

fn portable_name(name: &std::ffi::OsStr, depth: usize) -> Option<&str> {
    (depth < MAX_TREE_DEPTH)
        .then(|| name.to_str())
        .flatten()
        .filter(|text| tree_segment(text))
}

fn join_segment(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}/{name}")
    }
}

fn record_file(
    directory: &DiagnosticDirectory,
    name: &str,
    relative: &str,
    tree: &mut InstanceTree,
) {
    let metadata = directory
        .file(Path::new(name))
        .and_then(|file| file.metadata());
    match metadata {
        Ok(metadata) => tree.files.push(TreeFile {
            path: relative.to_owned(),
            size: metadata.len(),
            modified: metadata.modified().ok(),
        }),
        Err(_) => tree.skipped += 1,
    }
}

/// Every file below a pinned directory that a pack can name.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct InstanceTree {
    pub files: Vec<TreeFile>,
    /// Linked, special, unnamed or too deeply nested entries.
    pub skipped: usize,
}

/// One regular file a walk found, with the metadata a content cache stamp compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeFile {
    /// The slash-separated name relative to the walked directory.
    pub path: String,
    pub size: u64,
    pub modified: Option<std::time::SystemTime>,
}

const MAX_TREE_DEPTH: usize = 64;

fn tree_segment(name: &str) -> bool {
    !name.is_empty()
        && !matches!(name, "." | "..")
        && !name.contains(['/', '\\', ':'])
        && !name.ends_with(['.', ' '])
        && !name.chars().any(char::is_control)
}

fn open_diagnostic_directory(parent: &Dir, name: &std::ffi::OsStr) -> io::Result<Dir> {
    let directory = parent.open_dir_nofollow(name)?;
    #[cfg(windows)]
    {
        let metadata = directory.try_clone()?.into_std_file().metadata()?;
        if axlauncher_storage_layout::portable::is_reparse_point(&metadata) {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok(directory)
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/storage/src/instance_files.rs"]
mod tests;
