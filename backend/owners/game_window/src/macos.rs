// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{GameWindow, WindowProbe, matches_group};
use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CFType};
use objc2_core_graphics::{
    CGWindowListCopyWindowInfo, CGWindowListOption, kCGWindowBounds, kCGWindowLayer,
    kCGWindowNumber, kCGWindowOwnerPID,
};
use std::io;

#[allow(
    unsafe_code,
    reason = "CoreGraphics window dictionaries contain retained CFType values and the documented immutable CoreGraphics keys."
)]
pub(super) fn visible_windows(pids: &[u32]) -> io::Result<WindowProbe> {
    let list = CGWindowListCopyWindowInfo(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        0,
    )
    .ok_or_else(|| io::Error::other("could not enumerate game windows"))?;
    let mut windows = Vec::new();
    let list = unsafe { list.cast_unchecked::<CFType>() };
    for entry in list.iter() {
        let Some(dictionary) = entry.downcast_ref::<CFDictionary>() else {
            continue;
        };
        let number = |key: &CFString| -> Option<i32> {
            let value = unsafe { dictionary.value(std::ptr::from_ref(key).cast()) };
            unsafe { value.cast::<CFType>().as_ref() }?
                .downcast_ref::<CFNumber>()?
                .as_i32()
        };
        let Some(pid) =
            number(unsafe { kCGWindowOwnerPID }).and_then(|pid| u32::try_from(pid).ok())
        else {
            continue;
        };
        if !matches_group(pid, pids) || number(unsafe { kCGWindowLayer }) != Some(0) {
            continue;
        }
        let bounds = unsafe { dictionary.value(std::ptr::from_ref(kCGWindowBounds).cast()) };
        let Some(bounds) = (unsafe { bounds.cast::<CFType>().as_ref() })
            .and_then(|value| value.downcast_ref::<CFDictionary>())
        else {
            continue;
        };
        let dimension = |name: &str| -> Option<f64> {
            let key = CFString::from_str(name);
            let value = unsafe { bounds.value(std::ptr::from_ref(&*key).cast()) };
            unsafe { value.cast::<CFType>().as_ref() }?
                .downcast_ref::<CFNumber>()?
                .as_f64()
        };
        if dimension("Width").unwrap_or_default() < 160.0
            || dimension("Height").unwrap_or_default() < 120.0
        {
            continue;
        }
        if let Some(id) = number(unsafe { kCGWindowNumber }) {
            windows.push(GameWindow {
                pid,
                title: None,
                id: id as usize,
            });
        }
    }
    Ok(WindowProbe::Windows(windows))
}

pub(super) fn request_close(_window: &GameWindow) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        format!(
            "macOS game window {} requires process-group interruption",
            _window.id
        ),
    ))
}
