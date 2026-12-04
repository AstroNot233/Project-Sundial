// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs::File;
use std::sync::Arc;

use super::{Event, Output, ReplyObserver, State};
use tokio::sync::mpsc::UnboundedSender;

pub(super) struct Pending<Reply> {
    pub(super) sender: UnboundedSender<Event<Reply>>,
    pub(super) lock: Option<Arc<[File]>>,
    pub(super) observe: Option<ReplyObserver<Reply>>,
}

impl<Reply> Pending<Reply> {
    pub(super) fn deliver(&mut self, event: Event<Reply>) {
        if let Some(observe) = self.observe.as_mut() {
            observe(&event);
        }
        let _ = self.sender.send(event);
    }
}

impl<Reply> State<Reply> {
    pub(super) fn deliver(&mut self, output: Output<Reply>) -> Option<()> {
        match output {
            Output::Ready | Output::StartupFailed(_) => return None,
            Output::Retain(retain) => self.retained = retain,
            Output::Status(status) => self.status = Some(status),
            Output::Event { id, reply, .. } => {
                self.requests.get_mut(&id)?.deliver(Event::Reply(reply));
            }
            Output::Finished { id, result, .. } => {
                self.requests.remove(&id)?.deliver(Event::Finished(result));
            }
        }
        Some(())
    }
}
