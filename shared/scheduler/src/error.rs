// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

/// A request that could not complete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SchedulerError {
    #[error("the scheduler queue is full")]
    Busy,
    #[error("the scheduler is closed")]
    Closed,
    #[error("the event id was already submitted")]
    Duplicate,
    #[error("the command was cancelled")]
    Cancelled,
    #[error("handler {0} exceeded its deadline")]
    TimedOut(&'static str),
    #[error("handler {0} panicked")]
    Panicked(&'static str),
    #[error("no handler prepared a result")]
    Unhandled,
    #[error("the reply channel closed before the result arrived")]
    Interrupted,
}
