// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Process bootstrap for the desktop and embedded worker modes.
//!
//! The host initializes logging, dispatches worker subprocesses before GPUI is
//! initialized, starts the desktop event lifecycle, and hands
//! the completed startup snapshot to the frontend.
//! Worker mode must be dispatched before the desktop file sink is installed so
//! the loaded worker library owns its own sink.

use std::cell::{Cell, RefCell};
use std::io;
use std::rc::Rc;
use std::thread::JoinHandle;

use axlauncher_core::desktop::events::{DesktopEventStartupError, DesktopLifecycle};
use axlauncher_core::host_bootstrap::{self as bootstrap, DataDirectory};

pub use axlauncher_worker::Images as WorkerImages;

/// Embeds the six worker images in the calling platform binary.
#[macro_export]
macro_rules! worker_images {
    () => {
        $crate::WorkerImages::new(
            include_bytes!(env!(
                "AXLAUNCHER_DOWNLOAD_IMAGE",
                "Build the desktop launcher with pnpm build or pnpm dev."
            )),
            include_bytes!(env!(
                "AXLAUNCHER_ACCOUNT_IMAGE",
                "Build the desktop launcher with pnpm build or pnpm dev."
            )),
            include_bytes!(env!(
                "AXLAUNCHER_JAVA_DISCOVERY_IMAGE",
                "Build the desktop launcher with pnpm build or pnpm dev."
            )),
            include_bytes!(env!(
                "AXLAUNCHER_INSTANCE_SETTINGS_IMAGE",
                "Build the desktop launcher with pnpm build or pnpm dev."
            )),
            include_bytes!(env!(
                "AXLAUNCHER_INSTALL_IMAGE",
                "Build the desktop launcher with pnpm build or pnpm dev."
            )),
            include_bytes!(env!(
                "AXLAUNCHER_MODRINTH_IMAGE",
                "Build the desktop launcher with pnpm build or pnpm dev."
            )),
        )
    };
}

/// Runs one launcher process in embedded worker or desktop mode.
pub fn run(images: WorkerImages) -> std::process::ExitCode {
    if let Some(status) = images.dispatch() {
        return status;
    }
    let paths = bootstrap::data_dir_from_environment();
    bootstrap::initialize_logging(&paths);
    #[cfg(feature = "logging-smoke")]
    if std::env::var_os("AXLAUNCHER_LOG_SMOKE").is_some() {
        return run_logging_smoke();
    }
    match run_desktop(images, paths) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(error = %error, "launcher startup failed");
            eprintln!("Could not start the launcher: {error}");
            bootstrap::shutdown_logging();
            std::process::ExitCode::FAILURE
        }
    }
}

fn run_desktop(
    images: WorkerImages,
    paths: io::Result<DataDirectory>,
) -> Result<(), DesktopEventStartupError> {
    images.configure();
    let (snapshot, lifecycle) = bootstrap::start(paths)?;
    let lifecycle = Rc::new(RefCell::new(lifecycle));
    let shutdown = Rc::new(Cell::new(None));
    axlauncher_frontend::run(
        snapshot,
        Rc::clone(&lifecycle),
        Rc::clone(&shutdown),
        || {
            bootstrap::shutdown_logging();
        },
    );
    finish_desktop(&lifecycle, &shutdown);
    Ok(())
}

fn finish_desktop(lifecycle: &RefCell<DesktopLifecycle>, shutdown: &Cell<Option<JoinHandle<()>>>) {
    let reaper = shutdown
        .take()
        .or_else(|| lifecycle.borrow_mut().begin_shutdown());
    if let Some(reaper) = reaper {
        if reaper.join().is_err() {
            tracing::error!("desktop shutdown reaper panicked");
        }
        tracing::info!("desktop workers stopped");
    }
    bootstrap::shutdown_logging();
}

#[cfg(feature = "logging-smoke")]
fn run_logging_smoke() -> std::process::ExitCode {
    tracing::info!(target: "axlauncher_core::smoke", "main file logging smoke started");
    tracing::info!(
        target: "axlauncher_frontend::smoke",
        "desktop module split is active"
    );
    tracing::info!(target: "axlauncher_core::smoke", "main file logging smoke stopped");
    if bootstrap::shutdown_logging_for_smoke() {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}
