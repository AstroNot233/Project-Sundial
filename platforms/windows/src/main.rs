// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Windows entry point. The host owns process bootstrap and the frontend owns UI.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

const IMAGES: axlauncher_host::WorkerImages = axlauncher_host::worker_images!();

fn main() -> std::process::ExitCode {
    axlauncher_host::run(IMAGES)
}
