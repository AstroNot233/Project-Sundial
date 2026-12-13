// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::minecraft::WORKSPACE_DIRECTORY;

const APP_DIRECTORY: &str = "AXLauncher";

pub(super) struct ResolvedRoots {
    pub(super) portable: bool,
    pub(super) config: PathBuf,
    pub(super) workspace: PathBuf,
    pub(super) cache: PathBuf,
    pub(super) temp: PathBuf,
}

pub(super) fn resolve() -> io::Result<ResolvedRoots> {
    let local = dirs::data_local_dir().ok_or_else(|| missing_directory("local data"))?;
    let cache = dirs::cache_dir().ok_or_else(|| missing_directory("cache"))?;
    #[cfg(windows)]
    if let Some(workspace) = portable_workspace(&launcher_executable()?, &local)? {
        return Ok(ResolvedRoots {
            portable: true,
            config: workspace.clone(),
            workspace,
            cache: cache_path(&local, &cache)?,
            temp: absolute_directory(&std::env::temp_dir())?,
        });
    }
    installed_roots(&local, &cache, &std::env::temp_dir())
}

pub(super) fn installed_roots(
    local: &Path,
    cache: &Path,
    temp: &Path,
) -> io::Result<ResolvedRoots> {
    let config = absolute_directory(&local.join(APP_DIRECTORY))?;
    Ok(ResolvedRoots {
        portable: false,
        workspace: config.join(WORKSPACE_DIRECTORY),
        cache: cache_path(local, cache)?,
        temp: absolute_directory(temp)?,
        config,
    })
}

fn cache_path(local: &Path, cache: &Path) -> io::Result<PathBuf> {
    let path = if local == cache {
        cache.join(APP_DIRECTORY).join("cache")
    } else {
        cache.join(APP_DIRECTORY)
    };
    absolute_directory(&path)
}

#[cfg(windows)]
fn portable_workspace(executable: &Path, local: &Path) -> io::Result<Option<PathBuf>> {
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
        Ok(metadata) if crate::portable::is_real_directory(&metadata) => {
            writable(&workspace).map(|()| Some(workspace))
        }
        Ok(_) => Err(io::Error::other(format!(
            "{} exists but is not a real directory.",
            workspace.display()
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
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

/// A platform directory a caller-owned save dialog can start from.
pub fn user_directory() -> io::Result<PathBuf> {
    let directory = dirs::download_dir()
        .or_else(dirs::document_dir)
        .or_else(dirs::home_dir)
        .ok_or_else(|| missing_directory("home"))?;
    absolute_directory(&directory)
}

/// The executable image used to start embedded workers.
pub fn launcher_executable() -> io::Result<PathBuf> {
    if let Some(executable) = std::env::var_os("AXLAUNCHER_EXECUTABLE") {
        return dunce::canonicalize(executable);
    }
    #[cfg(target_os = "linux")]
    {
        Ok(PathBuf::from("/proc/self/exe"))
    }
    #[cfg(not(target_os = "linux"))]
    dunce::canonicalize(std::env::current_exe()?)
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/storage/layout/src/startup.rs"]
mod tests;

fn missing_directory(kind: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!("Cannot determine the system {kind} directory."),
    )
}

pub(crate) fn absolute_directory(path: &Path) -> io::Result<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Enter a directory.",
        ));
    }
    let path = std::path::absolute(path)?;
    match fs::metadata(&path) {
        Ok(metadata) if !metadata.is_dir() => Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            format!("{} is not a directory.", path.display()),
        )),
        Ok(_) => Ok(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(path),
        Err(error) => Err(error),
    }
}
