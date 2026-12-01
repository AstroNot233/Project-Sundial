// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, HashMap};

use jiff::ZonedDateTime;
use tracing::Level;

use super::record::LogRecord;

const WINDOW_NANOS: i128 = 1_000_000_000;
const MAX_THROTTLE_ENTRIES: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ThrottleKey {
    module: &'static str,
    level: Level,
    target: String,
    message: String,
}

struct ThrottleEntry {
    window_start: i128,
    suppressed: u64,
    last_timestamp: ZonedDateTime,
}

pub(super) enum Admission {
    Write(LogRecord),
    Suppressed,
    SummaryThenWrite(LogRecord, LogRecord),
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
        let key = ThrottleKey {
            module: record.module,
            level: record.level,
            target: record.target.clone(),
            message: record.message.clone(),
        };
        let now = record.timestamp.timestamp().as_nanosecond();
        let Some(entry) = self.entries.get_mut(&key) else {
            return self.insert(key, now, record);
        };
        if now.saturating_sub(entry.window_start) < WINDOW_NANOS {
            entry.suppressed = entry.suppressed.saturating_add(1);
            return Admission::Suppressed;
        }
        let summary = (entry.suppressed > 0).then(|| summary_record(&key, entry));
        entry.window_start = now;
        entry.suppressed = 0;
        entry.last_timestamp = record.timestamp.clone();
        match summary {
            Some(summary) => Admission::SummaryThenWrite(summary, record),
            None => Admission::Write(record),
        }
    }

    /// Takes one summary for every window that suppressed at least one record.
    pub fn pending_summaries(&mut self) -> Vec<LogRecord> {
        let pending: Vec<_> = self
            .entries
            .iter_mut()
            .filter(|(_, entry)| entry.suppressed > 0)
            .collect();
        let mut summaries = Vec::with_capacity(pending.len());
        for (key, entry) in pending {
            summaries.push(summary_record(key, entry));
            entry.suppressed = 0;
        }
        summaries
    }

    fn insert(&mut self, key: ThrottleKey, now: i128, record: LogRecord) -> Admission {
        if self.entries.len() >= MAX_THROTTLE_ENTRIES {
            return Admission::Write(record);
        }
        self.entries.insert(
            key,
            ThrottleEntry {
                window_start: now,
                suppressed: 0,
                last_timestamp: record.timestamp.clone(),
            },
        );
        Admission::Write(record)
    }
}

fn summary_record(key: &ThrottleKey, entry: &ThrottleEntry) -> LogRecord {
    let mut fields = BTreeMap::new();
    fields.insert("suppressed_count".to_owned(), entry.suppressed.to_string());
    LogRecord {
        timestamp: entry.last_timestamp.clone(),
        level: key.level,
        target: key.target.clone(),
        module: key.module,
        message: format!("suppressed {} duplicate log records", entry.suppressed),
        fields,
        span: None,
    }
}
