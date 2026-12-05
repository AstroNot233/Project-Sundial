//! Process lifecycle ports for the independent desktop host.

use std::io;

use axlauncher_observability::ShutdownReport;
use axlauncher_storage::{DataDir, DataPath};

use crate::desktop::{
    bootstrap::{self, StartupSnapshot},
    events::{DesktopEventStartupError, DesktopLifecycle},
};

/// The resolved launcher data directory passed through the bootstrap boundary.
pub type DataDirectory = DataDir;

/// Selects the launcher data directory and run mode.
pub fn resolve_data_directory() -> io::Result<DataDirectory> {
    let data = axlauncher_storage::startup_data_dir()?;
    prepare_data_directory(data)
}

/// Resolves the active L2 archive and its optional L3 account before logging.
pub fn prepare_data_directory(data: DataDirectory) -> io::Result<DataDirectory> {
    let archive = axlauncher_state::archives::prepare(&data).map_err(io::Error::other)?;
    let account = archive.account_root(&data);
    data.with_account(account)
}

/// Starts main-process file logging under the resolved data snapshot.
pub fn initialize_logging(paths: &io::Result<DataDirectory>) {
    let result = match paths {
        Ok(paths) => {
            axlauncher_observability::init_main_from_environment(paths.path(DataPath::Logs))
        }
        Err(error) => {
            eprintln!("Could not resolve the launcher data directory: {error}");
            axlauncher_observability::init_from_environment()
        }
    };
    if let Err(error) = result {
        eprintln!("Could not initialize logging: {error}");
    }
}

/// Flushes and joins the desktop file sink. Repeated calls are harmless.
pub fn shutdown_logging() -> bool {
    finish_logging(axlauncher_observability::shutdown(), false)
}

/// Flushes logging after the packaged smoke and requires an active file sink.
pub fn shutdown_logging_for_smoke() -> bool {
    finish_logging(axlauncher_observability::shutdown(), true)
}

fn finish_logging(report: Option<ShutdownReport>, require_sink: bool) -> bool {
    match report {
        Some(report) if report.timed_out => {
            eprintln!("axlauncher file logging: desktop shutdown timed out");
            false
        }
        Some(_) => true,
        None if require_sink => {
            eprintln!("axlauncher file logging: smoke mode started no file sink");
            false
        }
        None => true,
    }
}

/// Starts the desktop event lifecycle and observes the startup stages.
pub fn start(
    paths: io::Result<DataDirectory>,
) -> Result<(StartupSnapshot, DesktopLifecycle), DesktopEventStartupError> {
    let mut lifecycle = DesktopLifecycle::start()?;
    let snapshot = bootstrap::initialize(&mut lifecycle, paths);
    Ok((snapshot, lifecycle))
}
