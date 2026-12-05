// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::Instant;

use tracing::Instrument;

use super::Shared;
use crate::diagnostics::TraceOutcome;
use crate::dispatch::Job;

impl Shared {
    pub(super) async fn dispatch_observed(&self, job: Job) {
        let metadata = job.metadata();
        let started = Instant::now();
        let span = tracing::info_span!(
            "event.dispatch",
            event_id = %metadata.id.as_uuid(),
            event_kind = metadata.kind.payload_type,
            event_category = metadata.kind.category.as_str(),
            event_phase = metadata.kind.phase.as_str(),
            event_scope = metadata.scope.kind().as_str(),
            trace_id = %metadata.trace.trace_id,
            span_id = metadata.trace.span_id,
            parent_span_id = ?metadata.trace.parent_span_id,
        );
        let callbacks = self.registry.lock().expect("registry mutex").matching(
            job.event_type(),
            metadata.scope,
            metadata.id,
        );
        let report = job
            .dispatch(&self.trace, self.attempts, &callbacks)
            .instrument(span)
            .await;
        self.notify(|observer| observer.dispatched(metadata, report, started.elapsed()));
        self.trace
            .record(metadata, TraceOutcome::Dispatched(report));
        self.queue().complete(metadata);
        job.finish(report);
    }
}
