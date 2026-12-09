// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{GameWindow, WindowProbe, matches_group};
use std::io;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt, EventMask};
use x11rb::rust_connection::RustConnection;

fn atom(connection: &RustConnection, name: &[u8]) -> io::Result<u32> {
    connection
        .intern_atom(false, name)
        .map_err(io::Error::other)?
        .reply()
        .map(|reply| reply.atom)
        .map_err(io::Error::other)
}

pub(super) fn visible_windows(pids: &[u32]) -> io::Result<WindowProbe> {
    let Ok((connection, screen)) = x11rb::connect(None) else {
        return Ok(WindowProbe::Unsupported);
    };
    let root = connection
        .setup()
        .roots
        .get(screen)
        .ok_or_else(|| io::Error::other("missing X11 screen"))?
        .root;
    let clients = connection
        .get_property(
            false,
            root,
            atom(&connection, b"_NET_CLIENT_LIST")?,
            AtomEnum::WINDOW,
            0,
            4096,
        )
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?;
    let mut windows = Vec::new();
    for id in clients.value32().into_iter().flatten() {
        if let Ok(Some(window)) = describe(&connection, id, pids) {
            windows.push(window);
        }
    }
    Ok(WindowProbe::Windows(windows))
}

fn describe(connection: &RustConnection, id: u32, pids: &[u32]) -> io::Result<Option<GameWindow>> {
    let attributes = connection
        .get_window_attributes(id)
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?;
    if attributes.map_state != x11rb::protocol::xproto::MapState::VIEWABLE {
        return Ok(None);
    }
    let owner = connection
        .get_property(
            false,
            id,
            atom(connection, b"_NET_WM_PID")?,
            AtomEnum::CARDINAL,
            0,
            1,
        )
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?;
    let Some(pid) = owner.value32().and_then(|mut values| values.next()) else {
        return Ok(None);
    };
    if !matches_group(pid, pids) {
        return Ok(None);
    }
    let title = connection
        .get_property(
            false,
            id,
            atom(connection, b"_NET_WM_NAME")?,
            atom(connection, b"UTF8_STRING")?,
            0,
            512,
        )
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?;
    Ok(Some(GameWindow {
        pid,
        title: Some(String::from_utf8_lossy(&title.value).into_owned()),
        id: id as usize,
    }))
}

pub(super) fn request_close(window: &GameWindow) -> io::Result<()> {
    let (connection, _) = x11rb::connect(None).map_err(io::Error::other)?;
    if describe(&connection, window.id as u32, &[window.pid])?.is_none() {
        return Err(io::Error::other("game window owner changed"));
    }
    let event = ClientMessageEvent::new(
        32,
        window.id as u32,
        atom(&connection, b"WM_PROTOCOLS")?,
        [atom(&connection, b"WM_DELETE_WINDOW")?, 0, 0, 0, 0],
    );
    connection
        .send_event(false, window.id as u32, EventMask::NO_EVENT, event)
        .map_err(io::Error::other)?
        .check()
        .map_err(io::Error::other)?;
    connection.flush().map_err(io::Error::other)
}
