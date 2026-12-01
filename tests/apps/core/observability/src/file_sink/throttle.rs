// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;

use super::super::record::{LogRecord, SpanDetails};
use super::super::test_support::{utc_plus_eight, zoned};
use super::{MAX_THROTTLE_ENTRIES, Throttle};

fn record(message: &str, fields: &[(&str, &str)], span: Option<&str>) -> LogRecord {
    LogRecord {
        timestamp: zoned("2026-12-01T08:00:00+08:00", utc_plus_eight()),
        level: tracing::Level::INFO,
        target: "axlauncher_core::boot".to_owned(),
        module: "app",
        message: message.to_owned(),
        fields: fields
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect::<BTreeMap<_, _>>(),
        span: span.map(|name| SpanDetails {
            name: name.to_owned(),
            fields: BTreeMap::new(),
        }),
        summary: false,
    }
}

fn record_at(instant: &str, message: &str) -> LogRecord {
    let mut record = record(message, &[], None);
    record.timestamp = zoned(instant, utc_plus_eight());
    record
}

#[test]
fn same_message_with_different_fields_is_not_suppressed() {
    let mut throttle = Throttle::new();
    assert!(
        throttle
            .admit(record("same message", &[("attempt", "1")], None))
            .record
            .is_some()
    );
    assert!(
        throttle
            .admit(record("same message", &[("attempt", "2")], None))
            .record
            .is_some()
    );
}

#[test]
fn same_message_with_different_spans_is_not_suppressed() {
    let mut throttle = Throttle::new();
    assert!(
        throttle
            .admit(record("same message", &[], Some("first")))
            .record
            .is_some()
    );
    assert!(
        throttle
            .admit(record("same message", &[], Some("second")))
            .record
            .is_some()
    );
}

#[test]
fn storm_protection_survives_more_than_the_entry_cap() {
    let mut throttle = Throttle::new();
    for index in 0..300 {
        let index = index.to_string();
        let fields = [("index", index.as_str())];
        let _ = throttle.admit(record(&format!("distinct {index}"), &fields, None));
    }

    let first = throttle.admit(record("new storm", &[], None));
    assert!(first.record.is_some());
    let mut suppressed = 0;
    for _ in 0..100 {
        if throttle
            .admit(record("new storm", &[], None))
            .record
            .is_none()
        {
            suppressed += 1;
        }
    }
    assert!(suppressed > 0);
    assert!(throttle.entries.len() <= MAX_THROTTLE_ENTRIES);
}

#[test]
fn a_backward_clock_starts_a_new_window() {
    let mut throttle = Throttle::new();
    let first = throttle.admit(record_at("2026-12-01T08:00:10+08:00", "same error"));
    assert!(first.record.is_some());
    let suppressed = throttle.admit(record_at("2026-12-01T08:00:10.500+08:00", "same error"));
    assert!(suppressed.record.is_none());

    let backwards = throttle.admit(record_at("2026-12-01T07:00:00+08:00", "same error"));
    assert!(backwards.record.is_some());
    assert_eq!(backwards.summaries.len(), 1);
}

#[test]
fn an_expired_window_is_summarized_by_the_next_admission() {
    let mut throttle = Throttle::new();
    assert!(
        throttle
            .admit(record_at("2026-12-01T08:00:00+08:00", "same error"))
            .record
            .is_some()
    );
    for _ in 0..3 {
        assert!(
            throttle
                .admit(record_at("2026-12-01T08:00:00+08:00", "same error"))
                .record
                .is_none()
        );
    }
    let next = throttle.admit(record_at("2026-12-01T08:00:10+08:00", "different error"));
    assert_eq!(next.summaries.len(), 1);
    assert!(next.record.is_some());
    assert!(throttle.entries.len() <= MAX_THROTTLE_ENTRIES);
}
