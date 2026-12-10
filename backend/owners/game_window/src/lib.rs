// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Enumeration and graceful close requests for game-owned top-level windows.

use std::io;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
use windows as platform;
#[cfg(target_os = "linux")]
use x11 as platform;

#[derive(Debug, Clone)]
pub struct GameWindow {
    pid: u32,
    title: Option<String>,
    id: usize,
}
impl GameWindow {
    pub fn pid(&self) -> u32 {
        self.pid
    }
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }
}

pub enum WindowProbe {
    Windows(Vec<GameWindow>),
    Unsupported,
}

pub fn visible_windows(pids: &[u32]) -> io::Result<WindowProbe> {
    platform::visible_windows(pids)
}
pub fn request_close(window: &GameWindow) -> io::Result<()> {
    platform::request_close(window)
}

pub fn is_loader_window(title: &str) -> bool {
    let title = title.to_ascii_lowercase();
    [
        "fml",
        "quilt loader",
        "early loading",
        "early display",
        "loading minecraft",
    ]
    .iter()
    .any(|marker| title.contains(marker))
}

#[cfg(any(windows, test))]
fn game_class(class: &str) -> bool {
    class == "GLFW30" || older_game_class(class)
}

#[cfg(any(windows, test))]
#[axlauncher_attributes::compat(
    reason = "LWJGL 2 games use the LWJGL window class",
    remove_when = "Minecraft 1.12 and older are dropped"
)]
fn older_game_class(class: &str) -> bool {
    class == "LWJGL"
}

#[cfg(unix)]
fn matches_group(pid: u32, leaders: &[u32]) -> bool {
    rustix::process::Pid::from_raw(pid as i32)
        .and_then(|pid| rustix::process::getpgid(Some(pid)).ok())
        .is_some_and(|group| leaders.contains(&(group.as_raw_nonzero().get() as u32)))
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/game_window/src/lib.rs"]
mod tests;
