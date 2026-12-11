// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Whether this process may reach the public internet and scan the machine.

use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(false);

/// Lets this process reach Modrinth, install game files and scan for Java.
///
/// The desktop host enables it at startup. Embedders and tests stay offline
/// unless they opt in, so they never depend on the network or local disks.
pub fn enable() {
    ENABLED.store(true, Ordering::Relaxed);
}

pub(crate) fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Rejects network installs in a process that has not enabled system access.
pub(crate) fn check_install() -> Result<(), String> {
    if enabled() {
        return Ok(());
    }
    Err("Game installation is not enabled in this process.".into())
}
