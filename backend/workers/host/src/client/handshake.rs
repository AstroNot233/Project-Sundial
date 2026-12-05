// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io;

use super::{Handshake, Output, START_TIMEOUT, protocol};
use serde::de::DeserializeOwned;

pub(super) fn read_handshake<Reply: DeserializeOwned>(
    output: &mut impl io::Read,
) -> io::Result<()> {
    match protocol::read::<Output<Reply>>(output)? {
        Some(Output::Ready) => Ok(()),
        Some(Output::StartupFailed(error)) => Err(io::Error::other(error)),
        Some(_) => Err(io::Error::other(
            "unexpected message before the worker was ready",
        )),
        None => Err(io::Error::other(
            "worker exited before it was ready; restart the launcher if it was updated",
        )),
    }
}

pub(super) fn wait_for_ready(handshake: Handshake) -> io::Result<()> {
    handshake
        .recv_timeout(START_TIMEOUT)
        .map_err(|error| io::Error::other(format!("waiting for the worker: {error}")))?
}
