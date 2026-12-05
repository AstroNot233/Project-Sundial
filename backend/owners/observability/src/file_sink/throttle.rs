// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, HashMap};

use jiff::ZonedDateTime;
use tracing::Level;

use super::record::{LogRecord, SpanDetails};

const WINDOW_NANOS: i128 = 1_000_000_000;
const MAX_THROTTLE_ENTRIES: usize = 256;

type FieldKey = Vec<(String, String)>;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ThrottleKey {
    module: &'static str,
    level: Level,
    target: String,
    message: String,
    fields: FieldKey,
    span: Option<(String, FieldKey)>,
}

struct ThrottleEntry {
    window_start: i128,
    suppressed: u64,
    last_timestamp: ZonedDateTime,
}

/// Records and summaries produced by one admission decision.
pub(super) struct Admission {
    pub summaries: Vec<LogRecord>,
    pub record: Option<LogRecord>,
}

/// A bounded one-second deduplicator for identical events.
pub(super) struct Throttle {
    entries: HashMap<ThrottleKey, ThrottleEntry>,
}

impl Throttle {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    pub fn admit(&mut self, record: LogRecord) -> Admission {
        let key = key_for(&record);
        let now = record.timestamp.timestamp().as_nanosecond();
        let pending = self.expire(now);
        let Some(entry) = self.entries.get_mut(&key) else {
            let mut summaries = pending;
            summaries.extend(self.room_for_new(now));
            self.entries.insert(
                key,
                ThrottleEntry {
                    window_start: now,
                    suppressed: 0,
                    last_timestamp: record.timestamp.clone(),
                },
            );
            return Admission {
                summaries,
                record: Some(record),
            };
        };
        if now >= entry.window_start && now - entry.window_start < WINDOW_NANOS {
            entry.suppressed = entry.suppressed.saturating_add(1);
            return Admission {
                summaries: pending,
                record: None,
            };
        }
        let mut summaries = pending;
        if entry.suppressed > 0 {
            summaries.push(summary_record(&key, entry));
        }
        entry.window_start = now;
        entry.suppressed = 0;
        entry.last_timestamp = record.timestamp.clone();
        Admission {
            summaries,
            record: Some(record),
        }
    }

    /// Takes one summary for every window that suppressed at least one record.
    pub fn pending_summaries(&mut self) -> Vec<LogRecord> {
        let summaries: Vec<_> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.suppressed > 0)
            .map(|(key, entry)| summary_record(key, entry))
            .collect();
        for entry in self.entries.values_mut() {
            entry.suppressed = 0;
        }
        summaries
    }

    fn make_room(&mut self, now: i128) -> Vec<LogRecord> {
        let mut summaries = self.expire(now);
        let evictions = self.entries.len().saturating_sub(MAX_THROTTLE_ENTRIES - 1);
        for _ in 0..evictions {
            summaries.extend(self.remove_oldest().flatten());
        }
        summaries
    }

    fn expire(&mut self, now: i128) -> Vec<LogRecord> {
        let mut summaries = Vec::new();
        let expired: Vec<_> = self
            .entries
            .iter()
            .filter(|(_, entry)| {
                now >= entry.window_start && now - entry.window_start >= WINDOW_NANOS
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in expired {
            summaries.extend(
                self.entries
                    .remove(&key)
                    .and_then(|entry| summary_if_suppressed(&key, &entry)),
            );
        }
        summaries
    }

    fn room_for_new(&mut self, now: i128) -> Vec<LogRecord> {
        if self.entries.len() >= MAX_THROTTLE_ENTRIES {
            self.make_room(now)
        } else {
            Vec::new()
        }
    }

    fn remove_oldest(&mut self) -> Option<Option<LogRecord>> {
        let key = self
            .entries
            .iter()
            .min_by_key(|(_, entry)| entry.window_start)
            .map(|(key, _)| key.clone())?;
        let entry = self.entries.remove(&key)?;
        Some(summary_if_suppressed(&key, &entry))
    }
}

fn key_for(record: &LogRecord) -> ThrottleKey {
    ThrottleKey {
        module: record.module,
        level: record.level,
        target: record.target.clone(),
        message: record.message.clone(),
        fields: fields_of(&record.fields),
        span: record.span.as_ref().map(span_key),
    }
}

fn span_key(span: &SpanDetails) -> (String, FieldKey) {
    (span.name.clone(), fields_of(&span.fields))
}

fn fields_of(fields: &BTreeMap<String, String>) -> FieldKey {
    fields
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

fn summary_record(key: &ThrottleKey, entry: &ThrottleEntry) -> LogRecord {
    let mut fields: BTreeMap<_, _> = key.fields.iter().cloned().collect();
    fields.insert("suppressed_count".to_owned(), entry.suppressed.to_string());
    LogRecord {
        timestamp: entry.last_timestamp.clone(),
        level: key.level,
        target: key.target.clone(),
        module: key.module,
        message: format!("suppressed {} duplicate log records", entry.suppressed),
        fields,
        span: key.span.as_ref().map(|(name, fields)| SpanDetails {
            name: name.clone(),
            fields: fields.iter().cloned().collect(),
        }),
        summary: true,
    }
}

fn summary_if_suppressed(key: &ThrottleKey, entry: &ThrottleEntry) -> Option<LogRecord> {
    (entry.suppressed > 0).then(|| summary_record(key, entry))
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/observability/src/file_sink/throttle.rs"]
mod tests;
