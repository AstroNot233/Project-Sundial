//! Resolves the launcher storage snapshot before logging and desktop startup.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::install_marker::launcher_executable;
use crate::paths::{AXOLOTL_DIRECTORY, absolute_directory};
use crate::{DataDir, InstallMarker, is_real_directory};

const DATA_DIR_ENV: &str = "AXLAUNCHER_DATA_DIR";
const APP_DIRECTORY: &str = "AXLauncher";
const PORTABLE_DIRECTORIES: [&str; 2] = ["profiles", "share"];

/// Applies the desktop startup cascade using the current directory and executable.
pub fn startup_data_dir() -> io::Result<DataDir> {
    select(
        &std::env::current_dir()?,
        &launcher_executable()?,
        std::env::var_os(DATA_DIR_ENV)
            .filter(|root| !root.is_empty())
            .map(PathBuf::from),
        system_data_root,
        system_installation,
    )
}

fn select(
    current: &Path,
    executable: &Path,
    override_root: Option<PathBuf>,
    installed_root: impl FnOnce() -> io::Result<PathBuf>,
    registered: impl FnOnce(&Path) -> bool,
) -> io::Result<DataDir> {
    let candidate = portable_status(current)?;
    if candidate == PortableStatus::Ready {
        return DataDir::resolve_layers(installed_root()?, Some(current.to_owned()));
    }
    let marker = match InstallMarker::read_for_exe(executable) {
        Ok(marker) => marker.is_some(),
        Err(error) if error.kind() == io::ErrorKind::InvalidData => false,
        Err(error) => return Err(error),
    };
    if marker || registered(executable) {
        return DataDir::resolve_layers(installed_root()?, None);
    }
    if let Some(root) = override_root {
        return DataDir::isolated(root);
    }
    if candidate == PortableStatus::Occupied {
        return Err(portable_conflict(current));
    }
    let snapshot = DataDir::resolve_layers(installed_root()?, Some(current.to_owned()))?;
    initialize_portable(current)?;
    Ok(snapshot)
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
        if !PORTABLE_DIRECTORIES
            .iter()
            .any(|name| entry.file_name() == *name)
        {
            return Ok(PortableStatus::Occupied);
        }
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
        ["/usr/bin/axlauncher", "/usr/local/bin/axlauncher"]
            .iter()
            .any(|path| dunce::canonicalize(path).is_ok_and(|installed| installed == executable))
    }
    #[cfg(target_os = "macos")]
    {
        let relative = Path::new("AXLauncher.app/Contents/MacOS/axlauncher");
        executable == Path::new("/Applications").join(relative)
            || dirs::home_dir()
                .is_some_and(|home| executable == home.join("Applications").join(relative))
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        false
    }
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
