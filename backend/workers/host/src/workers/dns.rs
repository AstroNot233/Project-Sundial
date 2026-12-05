// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The host's name-resolution choice, attached to each worker request.

use std::sync::atomic::{AtomicBool, Ordering};

use axlauncher_network::DnsResolution;

static SYSTEM_RESOLVER: AtomicBool = AtomicBool::new(false);

/// Applies the settings choice to requests started after this call.
pub fn configure_dns(resolution: DnsResolution) {
    SYSTEM_RESOLVER.store(resolution == DnsResolution::System, Ordering::Relaxed);
}

/// The resolution new host clients and worker requests use.
pub fn dns_resolution() -> DnsResolution {
    if SYSTEM_RESOLVER.load(Ordering::Relaxed) {
        DnsResolution::System
    } else {
        DnsResolution::Doh
    }
}
