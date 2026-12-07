// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::minecraft::WORKSPACE_DIRECTORY;
use super::paths::{DataDir, RunMode, absolute_directory};

const DATA_DIR_ENV: &str = "AXLAUNCHER_DATA_DIR";
const APP_DIRECTORY: &str = "AXLauncher";

/// Finds the executable image used to launch embedded workers.
pub fn launcher_executable() -> io::Result<PathBuf> {
    if let Some(executable) = std::env::var_os("AXLAUNCHER_EXECUTABLE") {
        return dunce::canonicalize(executable);
    }
    #[cfg(target_os = "linux")]
    {
        return Ok(PathBuf::from("/proc/self/exe"));
    }
    #[cfg(not(target_os = "linux"))]
    dunce::canonicalize(std::env::current_exe()?)
}

impl DataDir {
    /// Resolves installed, isolated or platform-supported portable roots.
    pub fn startup() -> io::Result<Self> {
        if let Some(root) = std::env::var_os(DATA_DIR_ENV).filter(|root| !root.is_empty()) {
            return Self::isolated(root);
        }
        let local = dirs::data_local_dir().ok_or_else(|| missing_directory("local data"))?;
        let cache = dirs::cache_dir().ok_or_else(|| missing_directory("cache"))?;
        #[cfg(windows)]
        if let Some(portable) = portable_launcher(&launcher_executable()?, &local, &cache)? {
            return Ok(portable);
        }
        installed_launcher(&local, &cache, &std::env::temp_dir())
    }
}

pub(super) fn installed_launcher(local: &Path, cache: &Path, temp: &Path) -> io::Result<DataDir> {
    let config = absolute_directory(&local.join(APP_DIRECTORY))?;
    DataDir::from_resolved_roots(
        RunMode::Installed,
        config.clone(),
        config.join(WORKSPACE_DIRECTORY),
        cache_directory(local, cache)?,
        absolute_directory(temp)?,
    )
}

fn cache_directory(local: &Path, cache: &Path) -> io::Result<PathBuf> {
    let path = if local == cache {
        cache.join(APP_DIRECTORY).join("cache")
    } else {
        cache.join(APP_DIRECTORY)
    };
    absolute_directory(&path)
}

#[cfg(windows)]
fn portable_launcher(executable: &Path, local: &Path, cache: &Path) -> io::Result<Option<DataDir>> {
    let directory = executable.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "The launcher has no executable directory.",
        )
    })?;
    if [local.to_owned(), local.join(APP_DIRECTORY)]
        .iter()
        .any(|root| dunce::canonicalize(root).is_ok_and(|root| root == directory))
    {
        return Ok(None);
    }
    let workspace = directory.join(WORKSPACE_DIRECTORY);
    match fs::symlink_metadata(&workspace) {
        Ok(metadata) if is_real_directory(&metadata) => (),
        Ok(_) => {
            return Err(io::Error::other(format!(
                "{} exists but is not a real directory.",
                workspace.display()
            )));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    }
    writable(&workspace)?;
    DataDir::from_resolved_roots(
        RunMode::Portable,
        workspace.clone(),
        workspace,
        cache_directory(local, cache)?,
        absolute_directory(&std::env::temp_dir())?,
    )
    .map(Some)
}

#[cfg(windows)]
fn writable(directory: &Path) -> io::Result<()> {
    tempfile::Builder::new()
        .prefix(".axlauncher-write-check-")
        .tempfile_in(directory)
        .map(drop)
        .map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "The portable directory {} is not writable: {error}",
                    directory.display()
                ),
            )
        })
}

pub fn is_real_directory(metadata: &fs::Metadata) -> bool {
    metadata.is_dir() && !is_reparse_point(metadata)
}

#[cfg(windows)]
pub fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
pub fn is_reparse_point(_: &fs::Metadata) -> bool {
    false
}

fn missing_directory(kind: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!(
            "Cannot determine the system {kind} directory. Set {DATA_DIR_ENV} to use an isolated directory."
        ),
    )
}

#[cfg(all(test, windows))]
#[path = "../../../../../tests/backend/owners/storage/layout/src/startup.rs"]
mod tests;
