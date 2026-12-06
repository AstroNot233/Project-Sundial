//! Resolves the launcher storage snapshot before logging and desktop startup.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::install_marker::launcher_executable;
use crate::paths::{AXOLOTL_DIRECTORY, absolute_directory};
use crate::{DataDir, Document, InstallMarker, is_real_directory};

const DATA_DIR_ENV: &str = "AXLAUNCHER_DATA_DIR";
const APP_DIRECTORY: &str = "AXLauncher";
const PORTABLE_DIRECTORIES: [&str; 2] = ["profiles", "share"];

/// Applies the desktop startup cascade using the current directory and executable.
pub fn startup_data_dir() -> io::Result<DataDir> {
    let executable = launcher_executable()?;
    select(
        std::env::current_dir().and_then(scan_portable),
        std::env::var_os(DATA_DIR_ENV)
            .filter(|root| !root.is_empty())
            .map(PathBuf::from),
        system_data_root,
        || InstallMarker::read_for_exe(&executable).map(|marker| marker.is_some()),
        || system_installation(&executable),
        |current| portable_launch_directory(&executable, current),
    )
}

/// A manual installed-root selection must leave existing portable archives intact.
pub fn select_installed_data_dir(root: &Path) -> io::Result<DataDir> {
    let root = absolute_directory(root)?;
    if portable_status(&root)? == PortableStatus::Ready {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "{} is a portable archive. Launch it from its own directory.",
                root.display()
            ),
        ));
    }
    DataDir::isolated(root)
}

fn select(
    candidate: io::Result<(PathBuf, PortableStatus)>,
    override_root: Option<PathBuf>,
    installed_root: impl FnOnce() -> io::Result<PathBuf>,
    read_marker: impl FnOnce() -> io::Result<bool>,
    registered: impl FnOnce() -> bool,
    can_initialize: impl FnOnce(&Path) -> bool,
) -> io::Result<DataDir> {
    if let Ok((current, PortableStatus::Ready)) = &candidate {
        return portable_snapshot(installed_root()?, current.clone());
    }
    if let Err(error) = &candidate {
        eprintln!("Could not scan for a portable launcher directory: {error}");
    }
    if has_install_marker(read_marker()) || registered() {
        return DataDir::resolve_layers(installed_root()?, None);
    }
    if let Some(root) = override_root {
        return select_installed_data_dir(&root);
    }
    let (current, status) = candidate?;
    if !can_initialize(&current) {
        return DataDir::resolve_layers(installed_root()?, None);
    }
    initialize_portable_snapshot(installed_root()?, current, status)
}

fn scan_portable(current: PathBuf) -> io::Result<(PathBuf, PortableStatus)> {
    let status = portable_status(&current)?;
    Ok((current, status))
}

fn has_install_marker(marker: io::Result<bool>) -> bool {
    match marker {
        Ok(present) => present,
        Err(error) => {
            eprintln!("Could not use the Axolotl installation marker: {error}");
            false
        }
    }
}

fn initialize_portable_snapshot(
    global: PathBuf,
    current: PathBuf,
    status: PortableStatus,
) -> io::Result<DataDir> {
    if status == PortableStatus::Occupied {
        return Err(portable_conflict(&current));
    }
    let snapshot = portable_snapshot(global, current.clone())?;
    initialize_portable(&current)?;
    Ok(snapshot)
}

fn portable_launch_directory(executable: &Path, current: &Path) -> bool {
    #[cfg(target_os = "linux")]
    let app_image = std::env::var_os("APPIMAGE").map(PathBuf::from);
    #[cfg(target_os = "linux")]
    let executable = app_image.as_deref().unwrap_or(executable);
    let directory = executable.parent();
    #[cfg(target_os = "macos")]
    let directory = crate::install_marker::application_bundle(executable)
        .and_then(Path::parent)
        .or(directory);
    let distribution = directory.and_then(|path| dunce::canonicalize(path).ok());
    dunce::canonicalize(current)
        .ok()
        .is_some_and(|path| Some(path) == distribution)
}

fn portable_snapshot(global: PathBuf, current: PathBuf) -> io::Result<DataDir> {
    if current.starts_with(&global) {
        return Err(portable_conflict(&current));
    }
    DataDir::resolve_layers(global, Some(current))
}

fn system_data_root() -> io::Result<PathBuf> {
    let root = dirs::data_dir().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("Cannot determine the system data directory. Set {DATA_DIR_ENV}."),
        )
    })?;
    absolute_directory(&root.join(APP_DIRECTORY))
}

#[derive(PartialEq, Eq)]
enum PortableStatus {
    Ready,
    Vacant,
    Occupied,
}

fn portable_status(current: &Path) -> io::Result<PortableStatus> {
    let private = current.join(AXOLOTL_DIRECTORY);
    match fs::symlink_metadata(&private) {
        Ok(metadata) if !is_real_directory(&metadata) => return Ok(PortableStatus::Occupied),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(PortableStatus::Vacant),
        Err(error) => return Err(error),
    }
    for name in PORTABLE_DIRECTORIES {
        match fs::symlink_metadata(private.join(name)) {
            Ok(metadata) if is_real_directory(&metadata) => {}
            Ok(_) => return Ok(PortableStatus::Occupied),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(PortableStatus::Occupied);
            }
            Err(error) => return Err(error),
        }
    }
    for entry in fs::read_dir(&private)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_str().unwrap_or_default();
        if PORTABLE_DIRECTORIES.contains(&name) || Document::is_managed_entry(name) {
            continue;
        }
        return Ok(PortableStatus::Occupied);
    }
    Ok(PortableStatus::Ready)
}

fn initialize_portable(current: &Path) -> io::Result<()> {
    let pending = tempfile::Builder::new()
        .prefix(".axolotl-stage-")
        .tempdir_in(current)?;
    for name in PORTABLE_DIRECTORIES {
        fs::create_dir(pending.path().join(name))?;
    }
    match crate::instance_folders::rename_noreplace(
        pending.path(),
        &current.join(AXOLOTL_DIRECTORY),
    ) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            if portable_status(current)? == PortableStatus::Ready {
                Ok(())
            } else {
                Err(portable_conflict(current))
            }
        }
        Err(error) => Err(error),
    }
}

fn portable_conflict(current: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "{} is occupied by an incomplete or foreign launcher directory.",
            current.join(AXOLOTL_DIRECTORY).display()
        ),
    )
}

fn system_installation(executable: &Path) -> bool {
    let Ok(executable) = dunce::canonicalize(executable) else {
        return false;
    };
    #[cfg(windows)]
    {
        installed_on_windows(&executable)
    }
    #[cfg(target_os = "linux")]
    {
        linux_installation(&executable, dirs::home_dir().as_deref())
    }
    #[cfg(target_os = "macos")]
    {
        crate::install_marker::application_bundle(&executable)
            .and_then(Path::parent)
            .is_some_and(|parent| {
                parent == Path::new("/Applications")
                    || dirs::home_dir().is_some_and(|home| parent == home.join("Applications"))
            })
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        false
    }
}

#[cfg(target_os = "linux")]
fn linux_installation(executable: &Path, home: Option<&Path>) -> bool {
    [
        "/usr/bin/axlauncher",
        "/usr/local/bin/axlauncher",
        "/run/current-system/sw/bin/axlauncher",
    ]
    .into_iter()
    .map(PathBuf::from)
    .chain(home.into_iter().flat_map(|home| {
        [
            home.join(".local/bin/axlauncher"),
            home.join(".local/state/nix/profile/bin/axlauncher"),
            home.join(".nix-profile/bin/axlauncher"),
        ]
    }))
    .any(|path| dunce::canonicalize(path).is_ok_and(|installed| installed == executable))
}

#[cfg(windows)]
fn installed_on_windows(executable: &Path) -> bool {
    let matches =
        |registered: &Path| dunce::canonicalize(registered).is_ok_and(|path| path == executable);
    let app_paths = r"Software\Microsoft\Windows\CurrentVersion\App Paths\axlauncher.exe";
    if [
        windows_registry::CURRENT_USER,
        windows_registry::LOCAL_MACHINE,
    ]
    .into_iter()
    .filter_map(|hive| hive.open(app_paths).ok()?.get_string("").ok())
    .any(|path| matches(Path::new(&path)))
    {
        return true;
    }
    if windows_uninstall_registration(matches) {
        return true;
    }
    ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|root| {
            PathBuf::from(root)
                .join(APP_DIRECTORY)
                .join("axlauncher.exe")
        })
        .any(|path| matches(&path))
}

#[cfg(windows)]
fn windows_uninstall_registration(matches: impl Fn(&Path) -> bool) -> bool {
    const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    [
        windows_registry::CURRENT_USER,
        windows_registry::LOCAL_MACHINE,
    ]
    .into_iter()
    .flat_map(|hive| {
        [
            hive.options().read().wow64_64().open(UNINSTALL),
            hive.options().read().wow64_32().open(UNINSTALL),
        ]
    })
    .filter_map(Result::ok)
    .any(|tree| {
        tree.keys()
            .into_iter()
            .flatten()
            .filter_map(|name| uninstall_executable(&tree.open(name).ok()?))
            .any(|path| matches(&path))
    })
}

#[cfg(windows)]
fn uninstall_executable(entry: &windows_registry::Key) -> Option<PathBuf> {
    let name = entry.get_string("DisplayName").ok()?;
    if !matches!(name.as_str(), "Axolotl Launcher" | "AXLauncher") {
        return None;
    }
    let directory = PathBuf::from(entry.get_string("InstallLocation").ok()?);
    directory
        .is_absolute()
        .then(|| directory.join("axlauncher.exe"))
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/storage/src/startup_paths.rs"]
mod tests;
