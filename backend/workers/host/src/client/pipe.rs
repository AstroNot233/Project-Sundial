use std::io::{self, Write};
use std::sync::mpsc;

use tokio::sync::mpsc::UnboundedReceiver;

use crate::protocol::{self, Event, Input};
use axlauncher_observability::TraceContext;

/// Reply stream and cancellation handle for one in-flight request.
pub struct Request<Reply> {
    pub(super) receiver: UnboundedReceiver<Event<Reply>>,
    pub(super) writer: mpsc::Sender<WriteFrame>,
    pub(super) id: u64,
    pub(super) finished: bool,
    pub(super) trace: Option<TraceContext>,
}

impl<Reply> Request<Reply> {
    pub async fn next(&mut self) -> Option<Event<Reply>> {
        let event = self.receiver.recv().await;
        self.finished |= !matches!(event, Some(Event::Reply(_)));
        event
    }

    pub fn cancel(&self) {
        if !self.finished
            && let Ok(frame) = protocol::encode(&Input::<()>::Cancel { id: self.id })
        {
            let _ = self.writer.send(WriteFrame::Data(frame));
        }
    }

    pub const fn trace(&self) -> Option<TraceContext> {
        self.trace
    }
}

impl<Reply> Drop for Request<Reply> {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub(super) enum WriteFrame {
    Data(Vec<u8>),
    Close,
}

pub(super) fn write_requests(
    mut input: impl Write,
    outgoing: mpsc::Receiver<WriteFrame>,
) -> io::Result<()> {
    for message in outgoing {
        match message {
            WriteFrame::Data(frame) => input.write_all(&frame)?,
            WriteFrame::Close => return protocol::write(&mut input, &Input::<()>::Shutdown),
        }
    }
    Ok(())
}
