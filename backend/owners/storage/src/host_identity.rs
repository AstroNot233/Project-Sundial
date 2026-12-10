// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;

pub struct HostIdentity {
    pub user_name: Option<String>,
    pub home: Option<PathBuf>,
}

pub fn host_identity() -> HostIdentity {
    HostIdentity {
        user_name: std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).ok(),
        home: dirs::home_dir(),
    }
}

pub fn processor_name() -> Option<String> {
    let mut system = sysinfo::System::new().ok()?;
    system.refresh_cpu_specifics(sysinfo::CpuRefreshKind::nothing());
    system.cpus().first().map(|cpu| cpu.brand().to_owned())
}
