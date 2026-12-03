// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use crate::{Reply, SchedulerError};

#[derive(Debug, PartialEq, Eq)]
struct Failure(SchedulerError);

impl From<SchedulerError> for Failure {
    fn from(error: SchedulerError) -> Self {
        Self(error)
    }
}

#[test]
fn a_ready_reply_yields_its_value() {
    let reply: Reply<u8, Failure> = Reply::ready(Ok(7));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap_or_else(|error| panic!("runtime: {error}"));
    assert_eq!(runtime.block_on(reply), Ok(7));
}

#[test]
fn a_dropped_sender_is_interrupted() {
    let (sender, receiver) = futures::channel::oneshot::channel::<Result<u8, Failure>>();
    drop(sender);
    let reply: Reply<u8, Failure> = Reply::waiting(receiver);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap_or_else(|error| panic!("runtime: {error}"));
    assert_eq!(
        runtime.block_on(reply),
        Err(Failure(SchedulerError::Interrupted))
    );
}
