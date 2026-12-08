// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Folder publication and the namespaces shared with the profiles directory.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::{fs, io};

use axlauncher_storage_layout::{ManagedFile, PROFILE_LOCK_PREFIX, STAGING_PREFIX};
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use tempfile::NamedTempFile;

const MOVE_LOCK_EXTENSION: &str = "move-lock";

/// A private staging directory and its instance tree, beside the final instance.
pub fn stage_instance(instances: &Path) -> io::Result<(tempfile::TempDir, PathBuf)> {
    fs::create_dir_all(instances)?;
    let staging = tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .tempdir_in(instances)?;
    let directory = ManagedFile::StagedInstance.path(staging.path());
    fs::create_dir(&directory)?;
    Ok((staging, directory))
}

/// The private staging area owns its temporary directories until publication finishes.
pub struct MinecraftStaging(tempfile::TempDir);

impl MinecraftStaging {
    pub fn new(root: &Path, name: &str) -> io::Result<Self> {
        if Path::new(name)
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            != Some(name)
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (temporary, _) = stage_instance(&ManagedFile::MinecraftStaging.path(root))?;
        fs::create_dir(ManagedFile::MinecraftStagedFolder(name).path(temporary.path()))?;
        fs::create_dir(ManagedFile::MinecraftStagedInputs.path(temporary.path()))?;
        Ok(Self(temporary))
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }
}

/// Identifies names reserved for the launcher's lock and staging directories.
pub fn is_reserved_instance_directory(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with(PROFILE_LOCK_PREFIX) || name.starts_with(STAGING_PREFIX)
}

/// Keeps a holding path out of discovery until the returned lock is released.
pub fn reserve_instance_move(directory: &Path) -> io::Result<(PathBuf, NamedTempFile)> {
    let parent = directory.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let suffix = format!(".{MOVE_LOCK_EXTENSION}");
    let lock = tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .suffix(&suffix)
        .tempfile_in(parent)?;
    lock.as_file().lock()?;
    Ok((lock.path().with_extension(""), lock))
}

/// A folder restored from trash can be discovered after its holding lock is released.
pub fn instance_move_is_active(directory: &Path) -> io::Result<bool> {
    let holding_name = directory
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(STAGING_PREFIX));
    if !holding_name {
        return Ok(false);
    }
    let lock = directory.with_extension(MOVE_LOCK_EXTENSION);
    let file = match fs::File::open(lock) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return directory.try_exists().map(|exists| !exists);
        }
        Err(error) => return Err(error),
    };
    match file.try_lock_shared() {
        Err(fs::TryLockError::WouldBlock) => Ok(true),
        Err(fs::TryLockError::Error(error)) => Err(error),
        Ok(()) => directory.try_exists().map(|exists| !exists),
    }
}

/// An existing destination stays intact, including an empty directory.
pub fn move_instance_folder(directory: &Path, destination: &Path) -> io::Result<()> {
    rename_noreplace(directory, destination)
}

/// The directory entries and file stamps read during a profile copy.
pub struct InstanceFolderSnapshot(BTreeMap<PathBuf, Option<FileStamp>>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileStamp {
    pub(crate) size: u64,
    modified: SystemTime,
}

impl InstanceFolderSnapshot {
    /// Rejects a changed source before an in-place upgrade can replace it.
    pub fn check(&self, source: &Path, exclude_at_root: &[PathBuf]) -> io::Result<()> {
        let current = read_instance_folder(source, None, exclude_at_root)?;
        if self.0 == current.0 {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "The instance files changed while preparing the upgrade. Try again.",
            ))
        }
    }
}

/// Copies a profile into private staging without traversing links or special files.
pub fn copy_instance_folder(
    source: &Path,
    destination: &Path,
    exclude_at_root: &[PathBuf],
) -> io::Result<InstanceFolderSnapshot> {
    let destination = Dir::open_ambient_dir(destination, ambient_authority())?;
    read_instance_folder(source, Some(destination), exclude_at_root)
}

fn read_instance_folder(
    source: &Path,
    destination: Option<Dir>,
    exclude_at_root: &[PathBuf],
) -> io::Result<InstanceFolderSnapshot> {
    let parent = source.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let name = source.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let source = Dir::open_ambient_dir(parent, ambient_authority())?.open_dir_nofollow(name)?;
    let mut pending = vec![FolderRead {
        source,
        destination,
        relative: PathBuf::new(),
    }];
    let mut snapshot = BTreeMap::new();
    while let Some(folder) = pending.pop() {
        scan_folder(folder, exclude_at_root, &mut pending, &mut snapshot)?;
    }
    Ok(InstanceFolderSnapshot(snapshot))
}

struct FolderRead {
    source: Dir,
    destination: Option<Dir>,
    relative: PathBuf,
}

fn scan_folder(
    folder: FolderRead,
    exclude_at_root: &[PathBuf],
    pending: &mut Vec<FolderRead>,
    snapshot: &mut BTreeMap<PathBuf, Option<FileStamp>>,
) -> io::Result<()> {
    for entry in folder.source.entries()? {
        let entry = entry?;
        let name = entry.file_name();
        if folder.relative.as_os_str().is_empty()
            && exclude_at_root
                .iter()
                .any(|path| path.file_name() == Some(&name))
        {
            continue;
        }
        let path = folder.relative.join(&name);
        if entry.file_type()?.is_dir() {
            pending.push(folder.child(&name, path.clone())?);
            snapshot.insert(path, None);
        } else {
            let stamp = read_instance_file(
                &folder.source,
                folder.destination.as_ref(),
                Path::new(&name),
            )?;
            snapshot.insert(path, Some(stamp));
        }
    }
    Ok(())
}

impl FolderRead {
    fn child(&self, name: &std::ffi::OsStr, relative: PathBuf) -> io::Result<Self> {
        let source = self.source.open_dir_nofollow(name)?;
        let destination = self
            .destination
            .as_ref()
            .map(|destination| {
                destination.create_dir(name)?;
                destination.open_dir_nofollow(name)
            })
            .transpose()?;
        Ok(Self {
            source,
            destination,
            relative,
        })
    }
}

fn read_instance_file(
    source: &Dir,
    destination: Option<&Dir>,
    name: &Path,
) -> io::Result<FileStamp> {
    let unsafe_entry = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "Cannot copy a link or special file in the instance: {}",
                name.display()
            ),
        )
    };
    let metadata = source.symlink_metadata(name)?;
    if !metadata.is_file() {
        return Err(unsafe_entry());
    }
    let Some(destination) = destination else {
        return file_stamp(&metadata);
    };
    let mut read = OpenOptions::new();
    read.read(true).follow(FollowSymlinks::No);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use cap_std::fs::OpenOptionsExt;
        read.custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32);
    }
    let mut input = source.open_with(name, &read)?;
    let before = input.metadata()?;
    if !before.is_file() {
        return Err(unsafe_entry());
    }
    let mut output =
        destination.open_with(name, OpenOptions::new().write(true).create_new(true))?;
    let copied = io::copy(&mut input, &mut output)?;
    let permissions = before.permissions();
    let before = file_stamp(&before)?;
    let after = file_stamp(&input.metadata()?)?;
    if copied != before.size || before != after {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            format!(
                "The instance file {} changed while copying.",
                name.display()
            ),
        ));
    }
    output.set_permissions(portable_file_permissions(permissions))?;
    Ok(after)
}

pub(crate) fn portable_file_permissions(
    permissions: cap_std::fs::Permissions,
) -> cap_std::fs::Permissions {
    #[cfg(unix)]
    {
        use cap_std::fs::PermissionsExt;
        // Preserve ordinary access and executable bits without copying set-ID bits.
        cap_std::fs::Permissions::from_mode(permissions.mode() & 0o777)
    }
    #[cfg(not(unix))]
    permissions
}

pub(crate) fn file_stamp(metadata: &cap_std::fs::Metadata) -> io::Result<FileStamp> {
    Ok(FileStamp {
        size: metadata.len(),
        modified: metadata.modified()?.into_std(),
    })
}

pub(super) fn rename_noreplace(source: &Path, destination: &Path) -> io::Result<()> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};

        renameat_with(CWD, source, CWD, destination, RenameFlags::NOREPLACE)?;
        Ok(())
    }
    #[cfg(windows)]
    {
        atomicwrites::move_atomic(&shell_path(source)?, &shell_path(destination)?)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (source, destination);
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(windows)]
fn shell_path(path: &Path) -> io::Result<PathBuf> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    // Resolve the parent for Windows long paths, leaving the final entry
    // unresolved so a substituted junction can never move its target.
    Ok(parent.canonicalize()?.join(name))
}
