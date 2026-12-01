// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::Duration;

use crate::{Metrics, metric};

#[test]
fn counters_and_gauges_are_independent() {
    let metrics = Metrics::default();
    let counter = metrics.counter(metric::EVENT_ADMITTED);
    let gauge = metrics.gauge(metric::EVENT_QUEUED);

    counter.add(3);
    counter.inc();
    gauge.set(7);
    gauge.add(-2);

    assert_eq!(counter.get(), 4);
    assert_eq!(gauge.get(), 5);
    let snapshot = metrics.snapshot();
    assert_eq!(snapshot.counters.get(metric::EVENT_ADMITTED), Some(&4));
    assert_eq!(snapshot.gauges.get(metric::EVENT_QUEUED), Some(&5));
}

#[test]
fn histograms_keep_cumulative_buckets_and_overflow() {
    let metrics = Metrics::default();
    let histogram = metrics.histogram(metric::INSTALL_DURATION);

    histogram.observe(Duration::from_micros(500));
    histogram.observe(Duration::from_millis(2));
    histogram.observe(Duration::from_secs(600));

    let snapshot = histogram.snapshot();
    assert_eq!(snapshot.count, 3);
    assert_eq!(snapshot.overflow, 1);
    assert_eq!(snapshot.buckets.first().map(|bucket| bucket.count), Some(1));
    assert_eq!(snapshot.buckets.get(3).map(|bucket| bucket.count), Some(2));
    assert!(snapshot.sum_micros >= 600_000_000);
}

#[test]
fn snapshot_uses_stable_names() {
    let metrics = Metrics::default();
    metrics.counter(metric::LAUNCH_STARTED).inc();

    let snapshot = metrics.snapshot();
    assert!(snapshot.counters.contains_key(metric::LAUNCH_STARTED));
    assert!(!snapshot.counters.contains_key(metric::LAUNCH_FAILED));
}
