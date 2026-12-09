// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop application facades and process bootstrap for the independent host.

#[cfg(test)]
#[path = "../../../tests/support/marked_child.rs"]
mod marked_child;

pub mod desktop;
pub mod host_bootstrap;
mod launch_accounts;
mod secrets;

pub const BRAND_NAME: &str = "Axolotl Launcher";
