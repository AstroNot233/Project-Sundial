// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Correlation identity shared by events, spans and worker frames.
///
/// A root context starts a trace. A child keeps the trace identity and points
/// at the span that caused it. No payload, URL or credential belongs here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TraceContext {
    pub trace_id: Uuid,
    pub span_id: u64,
    pub parent_span_id: Option<u64>,
}

impl TraceContext {
    /// Starts a new trace with a random nonzero span identity.
    pub fn root() -> Self {
        Self {
            trace_id: Uuid::new_v4(),
            span_id: next_span_id(),
            parent_span_id: None,
        }
    }

    /// Starts a child span in the same trace.
    pub fn child(self) -> Self {
        Self {
            trace_id: self.trace_id,
            span_id: next_span_id(),
            parent_span_id: Some(self.span_id),
        }
    }

    pub const fn from_parts(trace_id: Uuid, span_id: u64, parent_span_id: Option<u64>) -> Self {
        Self {
            trace_id,
            span_id,
            parent_span_id,
        }
    }
}

fn next_span_id() -> u64 {
    let id = Uuid::new_v4().as_u128() as u64;
    id.max(1)
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/observability/src/trace.rs"]
mod tests;
