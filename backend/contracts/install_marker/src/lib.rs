// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The `.axolotl-install.json` wire contract shared with the Axolotl installer.
//!
//! The contract defines the schema, size cap, validation and marker location.
//! The installer owns atomic publication of the canonical wire bytes
//! ([`InstallMarker::to_bytes`]). Its probe can `#[path]`-include the contract
//! implementation without depending on launcher startup or storage.

mod install_marker;

#[cfg(target_os = "macos")]
pub use install_marker::application_bundle;
pub use install_marker::{
    FILE_NAME, InstallMarker, MAX_BYTES, SCHEMA_VERSION, install_directory, launcher_executable,
    marker_path,
};
