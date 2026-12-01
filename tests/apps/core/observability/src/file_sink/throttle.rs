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
    }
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
