// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::Duration;

use uuid::Uuid;

use crate::TraceContext;

/// The bounded result of one observed boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failure,
    Cancelled,
    Rejected,
    Retry,
    Panic,
    Skipped,
}

impl Outcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
            Self::Cancelled => "cancelled",
            Self::Rejected => "rejected",
            Self::Retry => "retry",
            Self::Panic => "panic",
            Self::Skipped => "skipped",
        }
    }
}

/// A credential-free projection of one dispatched event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventObservation {
    pub event_id: Uuid,
    pub kind: &'static str,
    pub category: &'static str,
    pub phase: &'static str,
    pub scope: &'static str,
    pub trace: TraceContext,
    pub outcome: Outcome,
}

/// A completed operation that a hook may inspect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OperationObservation {
    pub operation: &'static str,
    pub trace: TraceContext,
    pub outcome: Outcome,
    pub elapsed: Duration,
}

/// A hook that panicked while observing one boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookFailure {
    pub hook: &'static str,
    pub operation: &'static str,
    pub count: u64,
}
