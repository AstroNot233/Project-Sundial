use axlauncher_storage::WorkerLibrary;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use crate::account_client;
use crate::accounts::Reply;
use crate::client::Service;
use crate::java_discovery;
use crate::native::{self, Image, LOG_DIRECTORY_VARIABLE, WORKER_ARGUMENT};
use crate::{instance_settings, modrinth, settings_client};

#[derive(Clone, Copy)]
pub struct Images {
    pub downloads: Image,
    pub accounts: Image,
    pub java_discovery: Image,
    pub instance_settings: Image,
    pub install: Image,
    pub modrinth: Image,
}

impl Images {
    pub const fn new(
        downloads: &'static [u8],
        accounts: &'static [u8],
        java_discovery: &'static [u8],
        instance_settings: &'static [u8],
        install: &'static [u8],
        modrinth: &'static [u8],
    ) -> Self {
        Self {
            downloads: Image::new(WorkerLibrary::Downloads, downloads),
            accounts: Image::new(WorkerLibrary::Accounts, accounts),
            java_discovery: Image::new(WorkerLibrary::JavaDiscovery, java_discovery),
            instance_settings: Image::new(WorkerLibrary::InstanceSettings, instance_settings),
            install: Image::new(WorkerLibrary::Install, install),
            modrinth: Image::new(WorkerLibrary::Modrinth, modrinth),
        }
    }

    /// Registers bundled images without starting workers.
    pub fn configure(self) {
        let executable =
            worker_executable().map_err(|error| format!("Could not locate the launcher: {error}"));
        self.configure_services(executable);
    }

    /// Registers images when the launcher is invoked through a specific executable.
    pub fn configure_for_executable(self, executable: PathBuf) {
        self.configure_services(Ok(executable));
    }

    fn configure_services(self, executable: Result<PathBuf, String>) {
        crate::downloads::configure(self.downloads, executable.clone());
        java_discovery::configure(self.java_discovery, executable.clone());
        settings_client::configure(self.instance_settings, executable.clone());
        account_client::configure(self.accounts, executable.clone());
        modrinth::configure(self.modrinth, executable.clone());
        crate::installer_client::configure(self.install, executable);
    }

    /// Stops intake for every embedded worker without waiting for reaping.
    pub fn begin_shutdown() -> WorkerShutdown {
        let accounts = account_client::take_workers();
        let settings = settings_client::take_workers();
        let catalogs = modrinth::take_workers();
        let installs = crate::installer_client::close();
        crate::downloads::close();
        java_discovery::close();
        for worker in &accounts {
            worker.close();
        }
        for worker in &settings {
            worker.close();
        }
        for worker in &catalogs {
            worker.close();
        }
        WorkerShutdown {
            accounts,
            settings,
            catalogs,
            installs,
        }
    }

    /// Recognizes worker mode before opening a GUI or reading user settings.
    pub fn dispatch(self) -> Option<ExitCode> {
        let mut arguments = std::env::args_os().skip(1);
        if arguments.next().as_deref() != Some(OsStr::new(WORKER_ARGUMENT)) {
            return None;
        }
        let result = self.run_worker(arguments);
        Some(if result == 0 {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        })
    }

    fn run_worker(self, mut arguments: impl Iterator<Item = std::ffi::OsString>) -> i32 {
        let (Some(kind), Some(path), None) = (arguments.next(), arguments.next(), arguments.next())
        else {
            return crate::server::startup_failed("invalid worker arguments");
        };
        let Some(image) = [
            self.downloads,
            self.accounts,
            self.java_discovery,
            self.instance_settings,
            self.install,
            self.modrinth,
        ]
        .into_iter()
        .find(|image| image.matches(&kind)) else {
            return crate::server::startup_failed("unknown embedded worker");
        };
        if let Err(error) = start_worker_logging(image) {
            return crate::server::startup_failed(error);
        }
        tracing::info!(
            target: "axlauncher_worker::logging",
            worker_kind = image.log_kind(),
            "embedded worker started"
        );
        let status = native::run(image, Path::new(&path)).unwrap_or_else(|error| {
            tracing::error!(
                target: "axlauncher_worker::logging",
                error = %error,
                "embedded worker failed"
            );
            crate::server::startup_failed(error)
        });
        tracing::info!(
            target: "axlauncher_worker::logging",
            worker_kind = image.log_kind(),
            "embedded worker stopped"
        );
        shutdown_worker_logging();
        status
    }
}

fn start_worker_logging(image: Image) -> Result<(), String> {
    let directory = std::env::var_os(LOG_DIRECTORY_VARIABLE)
        .map(PathBuf::from)
        .ok_or_else(|| format!("The embedded worker did not receive {LOG_DIRECTORY_VARIABLE}."))?;
    axlauncher_observability::init_worker_from_environment(
        directory,
        image.log_module(),
        image.log_kind(),
    )
    .map_err(|error| format!("Could not initialize worker file logging: {error}"))
}

fn shutdown_worker_logging() {
    if let Some(report) = axlauncher_observability::shutdown()
        && report.timed_out
    {
        eprintln!("axlauncher file logging: worker shutdown timed out");
    }
}

/// Intake already stopped; waits for every process and its scratch files.
pub struct WorkerShutdown {
    accounts: Vec<Arc<Service<Reply>>>,
    settings: Vec<Arc<Service<instance_settings::Reply>>>,
    catalogs: Vec<Arc<Service<modrinth::Reply>>>,
    installs: crate::installer_client::InstallShutdown,
}

impl WorkerShutdown {
    pub fn reap(self) {
        for worker in self.accounts {
            worker.close_and_wait();
        }
        for worker in self.settings {
            worker.close_and_wait();
        }
        for worker in self.catalogs {
            worker.close_and_wait();
        }
        crate::downloads::wait_closed();
        java_discovery::wait_closed();
        self.installs.reap();
    }
}

/// A launcher that starts the binary through a loader sets this, because
/// `/proc/self/exe` then names the loader rather than this image.
const EXECUTABLE_VARIABLE: &str = "AXLAUNCHER_EXECUTABLE";

/// Linux must exec the running image, even if the package has replaced its path.
fn worker_executable() -> io::Result<PathBuf> {
    if let Some(executable) = std::env::var_os(EXECUTABLE_VARIABLE) {
        return Ok(PathBuf::from(executable));
    }
    if cfg!(target_os = "linux") {
        return Ok(PathBuf::from("/proc/self/exe"));
    }
    std::env::current_exe()
}

#[cfg(all(test, target_os = "linux"))]
#[path = "../../../../tests/apps/core/lib/src/bootstrap.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../tests/apps/core/lib/src/bootstrap/logging.rs"]
mod logging_tests;
use std::io;
