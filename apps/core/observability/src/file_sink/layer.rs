// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::TrySendError;

use tracing::level_filters::LevelFilter;
use tracing::span::Attributes;
use tracing::subscriber::Subscriber;
use tracing::{Event, Level};
use tracing_subscriber::layer::{Context, Layer};
use tracing_subscriber::registry::LookupSpan;

use super::clock::Clock;
use super::counters::SinkCounters;
use super::record::{LogRecord, SpanDetails, collect_event, collect_span_update};
use super::writer::{WriterCommand, WriterSender};
use super::{ModuleRouting, ProcessKind};
use crate::cleanup::LogMetrics;
use crate::log_modules::route_module;

/// A non-blocking tracing layer that routes records to the file writer.
pub struct FileSinkLayer {
    pub(super) sender: WriterSender,
    pub(super) level: Arc<AtomicU8>,
    pub(super) counters: Arc<SinkCounters>,
    pub(super) metrics: LogMetrics,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) routing: ModuleRouting,
    pub(super) process: ProcessKind,
}

impl<S> Layer<S> for FileSinkLayer
where
    S: Subscriber + for<'lookup> LookupSpan<'lookup>,
{
    fn on_new_span(
        &self,
        attributes: &Attributes<'_>,
        id: &tracing::span::Id,
        ctx: Context<'_, S>,
    ) {
        if let Some(span) = ctx.span(id) {
            let details = SpanDetails::from_attributes(attributes);
            span.extensions_mut().insert(details);
        }
    }

    fn on_record(
        &self,
        id: &tracing::span::Id,
        values: &tracing::span::Record<'_>,
        ctx: Context<'_, S>,
    ) {
        let Some(span) = ctx.span(id) else {
            return;
        };
        let updates = collect_span_update(values);
        if let Some(details) = span.extensions_mut().get_mut::<SpanDetails>() {
            details.fields.extend(updates);
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let metadata = event.metadata();
        if !accepts(self.level.load(Ordering::Relaxed), metadata.level()) {
            return;
        }
        let (message, fields) = collect_event(event);
        let module = match self.routing {
            ModuleRouting::ByTarget => route_module(metadata.target()),
            ModuleRouting::Fixed { module } => module,
        };
        let timestamp = self.clock.now();
        let record = LogRecord {
            timestamp,
            level: *metadata.level(),
            target: metadata.target().to_owned(),
            module,
            message,
            fields,
            span: span_details(&ctx, event),
            summary: false,
        };
        self.enqueue(record);
    }
}

impl FileSinkLayer {
    fn enqueue(&self, record: LogRecord) {
        let sender = self
            .sender
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(sender) = sender.as_ref() else {
            self.counters
                .rejected_after_shutdown
                .fetch_add(1, Ordering::Relaxed);
            self.metrics.record_rejected_after_shutdown();
            return;
        };
        if self.counters.dead.load(Ordering::Relaxed) {
            self.counters.dropped_io.fetch_add(1, Ordering::Relaxed);
            self.metrics.record_io_drop();
            return;
        }
        if let Err(error) = sender.try_send(WriterCommand::Record(record)) {
            record_drop(&self.counters, &self.metrics, error);
        }
    }

    /// The process label written to each record and file name.
    pub fn process(&self) -> &ProcessKind {
        &self.process
    }

    /// The level currently applied to this layer.
    pub fn level(&self) -> LevelFilter {
        decode_level(self.level.load(Ordering::Relaxed))
    }
}

fn accepts(encoded_filter: u8, level: &Level) -> bool {
    let filter = decode_level(encoded_filter);
    filter != LevelFilter::OFF && LevelFilter::from_level(*level) <= filter
}

pub(super) fn encode_level(level: LevelFilter) -> u8 {
    match level {
        LevelFilter::OFF => 0,
        LevelFilter::ERROR => 1,
        LevelFilter::WARN => 2,
        LevelFilter::INFO => 3,
        LevelFilter::DEBUG => 4,
        LevelFilter::TRACE => 5,
    }
}

pub(super) fn decode_level(value: u8) -> LevelFilter {
    match value {
        0 => LevelFilter::OFF,
        1 => LevelFilter::ERROR,
        2 => LevelFilter::WARN,
        3 => LevelFilter::INFO,
        4 => LevelFilter::DEBUG,
        _ => LevelFilter::TRACE,
    }
}

fn span_details<S>(ctx: &Context<'_, S>, event: &Event<'_>) -> Option<SpanDetails>
where
    S: Subscriber + for<'lookup> LookupSpan<'lookup>,
{
    let scope = ctx.event_scope(event)?;
    let mut innermost = None;
    let mut trace = BTreeMap::new();
    for span in scope.from_root() {
        if let Some(details) = span.extensions().get::<SpanDetails>() {
            trace.extend(
                ["trace_id", "span_id", "parent_span_id"]
                    .into_iter()
                    .filter_map(|key| details.fields.get(key).map(|value| (key, value.clone()))),
            );
            innermost = Some(details.clone());
        }
    }
    if let Some(details) = &mut innermost {
        for (key, value) in trace {
            details.fields.entry(key.to_owned()).or_insert(value);
        }
    }
    innermost
}

fn record_drop(counters: &SinkCounters, metrics: &LogMetrics, error: TrySendError<WriterCommand>) {
    match error {
        TrySendError::Full(_) => {
            counters.dropped_queue_full.fetch_add(1, Ordering::Relaxed);
            metrics.record_queue_full();
        }
        TrySendError::Disconnected(_) => {
            counters.dead.store(true, Ordering::Relaxed);
            counters.dropped_io.fetch_add(1, Ordering::Relaxed);
            metrics.record_io_drop();
        }
    }
}
