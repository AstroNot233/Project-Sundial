// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use futures::channel::oneshot;

/// The asynchronous result of one submitted command.
///
/// Dropping the reply discards the result but does not cancel the command.
#[must_use = "dropping a reply discards the result, not the command"]
pub struct Reply<T, E> {
    result: ReplyResult<T, E>,
}

enum ReplyResult<T, E> {
    Ready(Option<Result<T, E>>),
    Waiting(oneshot::Receiver<Result<T, E>>),
}

impl<T, E> Reply<T, E> {
    pub const fn ready(result: Result<T, E>) -> Self {
        Self {
            result: ReplyResult::Ready(Some(result)),
        }
    }

    pub const fn waiting(receiver: oneshot::Receiver<Result<T, E>>) -> Self {
        Self {
            result: ReplyResult::Waiting(receiver),
        }
    }
}

impl<T, E> std::marker::Unpin for Reply<T, E> {}

impl<T, E> Future for Reply<T, E>
where
    E: From<crate::SchedulerError>,
{
    type Output = Result<T, E>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let result = match &mut this.result {
            ReplyResult::Ready(result) => result
                .take()
                .unwrap_or(Err(crate::SchedulerError::Interrupted.into())),
            ReplyResult::Waiting(receiver) => match Pin::new(receiver).poll(context) {
                Poll::Ready(Ok(result)) => result,
                Poll::Ready(Err(_)) => Err(crate::SchedulerError::Interrupted.into()),
                Poll::Pending => return Poll::Pending,
            },
        };
        match result {
            Ok(value) => Poll::Ready(Ok(value)),
            Err(error) => Poll::Ready(Err(error)),
        }
    }
}
