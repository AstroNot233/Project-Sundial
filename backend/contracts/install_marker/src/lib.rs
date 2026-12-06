// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The `.axolotl-install.json` wire contract shared with the Axolotl installer.
//!
//! Both sides read and write the same marker, so this crate owns everything
//! that decides whether a marker is accepted: the document and its schema
//! version, the 4096-byte read cap, the macOS bundle path rule, the channel and
//! installer-kind token rules, and the rule that selects the launcher
//! executable on Linux.
//!
//! The crate stops at the canonical wire bytes ([`InstallMarker::to_bytes`]).
//! Atomic publication stays with `axlauncher_storage`, which owns the atomic
//! writer: it calls `write_install_marker`, and the installer keeps its own
//! writer. This also keeps `install_marker.rs` free of crate-relative imports,
//! so the installer's probe can `#[path]`-include that one file unchanged.

mod install_marker;

#[cfg(target_os = "macos")]
pub use install_marker::application_bundle;
pub use install_marker::{
    FILE_NAME, InstallMarker, MAX_BYTES, SCHEMA_VERSION, install_directory, launcher_executable,
    marker_path,
};
