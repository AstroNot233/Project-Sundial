// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#[cfg(windows)]
#[path = "tree/windows.rs"]
mod platform;
#[cfg(unix)]
#[path = "tree/unix.rs"]
mod platform;
pub(super) use platform::Tree;
