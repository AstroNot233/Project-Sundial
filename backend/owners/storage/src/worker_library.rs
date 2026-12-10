// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub enum WorkerLibrary {
    Downloads,
    Accounts,
    JavaDiscovery,
    Install,
    Modrinth,
}

impl WorkerLibrary {
    pub fn name(self) -> &'static str {
        match self {
            Self::Downloads => "downloads",
            Self::Accounts => "accounts",
            Self::JavaDiscovery => "java-discovery",
            Self::Install => "install",
            Self::Modrinth => "modrinth",
        }
    }

    pub fn log_module(self) -> &'static str {
        match self {
            Self::Downloads => "downloads",
            Self::Accounts => "accounts",
            Self::JavaDiscovery => "java",
            Self::Install => "install",
            Self::Modrinth => "content",
        }
    }

    pub fn path(self, scratch: &Path) -> PathBuf {
        scratch.join(
            std::env::consts::DLL_PREFIX.to_owned() + self.name() + std::env::consts::DLL_SUFFIX,
        )
    }
}
