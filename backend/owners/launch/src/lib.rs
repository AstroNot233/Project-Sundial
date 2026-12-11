// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Launching: arguments, Java runtime selection and process lifecycle.

pub mod arguments;
pub mod artifacts;
pub mod chain;
pub mod classpath;
#[path = "process/contained.rs"]
pub mod contained;
pub mod flow;
mod jar;
mod java;
mod language;
pub mod natives;
pub mod plan;
mod platform;
mod process;
pub mod rules;
#[path = "version/document.rs"]
pub mod version;

pub use arguments::Values;
pub use chain::{ChainError, merge, resolve};
pub use flow::{FlowError, LaunchOutcome, LaunchRequest};
pub use jar::JarReader;
pub use java::{
    JavaRuntime, SystemJava,
    memory::{HeapDefaults, HeapPolicy},
};
pub use language::GameLanguage;
pub use plan::{Layout, Session};
pub use rules::Target;
pub use version::Version;

/// Shared executable probes and path exclusions used by Java discovery.
pub mod java_paths {
    #[cfg(windows)]
    pub use crate::platform::contains_excluded_java_directory;
    pub use crate::platform::{
        bundle_home, excluded_from_discovery, executable_in, executable_in_home, managed_executable,
    };
}

pub use axlauncher_spi::game::{LaunchCommand, LaunchError};
pub use axlauncher_spi::{Java, JavaMode};

use axlauncher_spi::game::Launcher;

/// Starts the command as a child process and waits for it.
#[derive(Debug, Default)]
pub struct ProcessLauncher;

impl Launcher for ProcessLauncher {
    async fn launch(
        &self,
        launch: axlauncher_spi::game::GameLaunch<'_>,
    ) -> Result<axlauncher_spi::game::GameRun, LaunchError> {
        process::run(launch).await
    }
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/launch/src/lib.rs"]
mod tests;
#[cfg(test)]
pub(crate) use tests::TempDir as TestTempDir;
