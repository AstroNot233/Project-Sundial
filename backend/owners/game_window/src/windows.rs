// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{GameWindow, WindowProbe, game_class};
use std::io;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    PostMessageW, WM_CLOSE,
};

struct Enumeration<'a> {
    pids: &'a [u32],
    windows: Vec<GameWindow>,
}

#[allow(
    unsafe_code,
    reason = "EnumWindows invokes the synchronous callback only while its stack context remains live."
)]
pub(super) fn visible_windows(pids: &[u32]) -> io::Result<WindowProbe> {
    let mut enumeration = Enumeration {
        pids,
        windows: Vec::new(),
    };
    if unsafe {
        EnumWindows(
            Some(collect),
            std::ptr::from_mut(&mut enumeration) as LPARAM,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(WindowProbe::Windows(enumeration.windows))
}

#[allow(
    unsafe_code,
    reason = "The callback context is the exclusive live Enumeration passed synchronously by visible_windows."
)]
extern "system" fn collect(window: HWND, parameter: LPARAM) -> i32 {
    let enumeration = unsafe { &mut *(parameter as *mut Enumeration<'_>) };
    if let Some(window) = describe(window, enumeration.pids) {
        enumeration.windows.push(window);
    }
    1
}

#[allow(
    unsafe_code,
    reason = "Win32 writes bounded UTF-16 strings and a PID into live stack buffers for this enumerated window."
)]
fn describe(window: HWND, pids: &[u32]) -> Option<GameWindow> {
    let mut pid = 0;
    let mut class = [0u16; 128];
    let mut title = [0u16; 512];
    let (class_length, title_length) = unsafe {
        GetWindowThreadProcessId(window, &mut pid);
        if !pids.contains(&pid) || IsWindowVisible(window) == 0 {
            return None;
        }
        (
            GetClassNameW(window, class.as_mut_ptr(), class.len() as i32),
            GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32),
        )
    };
    if !game_class(&String::from_utf16_lossy(
        class.get(..class_length.max(0) as usize)?,
    )) {
        return None;
    }
    Some(GameWindow {
        pid,
        title: Some(String::from_utf16_lossy(
            title.get(..title_length.max(0) as usize)?,
        )),
        id: window as usize,
    })
}

#[allow(
    unsafe_code,
    reason = "WM_CLOSE is posted only after rechecking the window still belongs to the recorded process."
)]
pub(super) fn request_close(window: &GameWindow) -> io::Result<()> {
    let handle = window.id as HWND;
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(handle, &mut pid);
    }
    if pid != window.pid {
        return Err(io::Error::other("game window owner changed"));
    }
    if unsafe { PostMessageW(handle, WM_CLOSE, 0, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
