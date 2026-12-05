// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Duration buckets in microseconds. The last bucket catches every longer
/// operation in its own overflow counter.
const DURATION_BUCKETS_MICROS: [u64; 16] = [
    1_000,
    5_000,
    10_000,
    25_000,
    50_000,
    100_000,
    250_000,
    500_000,
    1_000_000,
    2_500_000,
    5_000_000,
    10_000_000,
    30_000_000,
    60_000_000,
    120_000_000,
    300_000_000,
];

/// A process-local metrics registry.
///
/// Low-frequency boundaries use [`Metrics::global`]. Tests create their own
/// registry so they never depend on another test's counters.
#[derive(Clone, Debug, Default)]
pub struct Metrics(Arc<MetricsInner>);

#[derive(Debug, Default)]
struct MetricsInner {
    counters: Mutex<BTreeMap<&'static str, Arc<AtomicU64>>>,
    gauges: Mutex<BTreeMap<&'static str, Arc<AtomicI64>>>,
    histograms: Mutex<BTreeMap<&'static str, Arc<HistogramState>>>,
}

static GLOBAL: OnceLock<Metrics> = OnceLock::new();

impl Metrics {
    /// The registry shared by the desktop process and its instrumentation.
    pub fn global() -> Metrics {
        GLOBAL.get_or_init(Metrics::default).clone()
    }

    pub fn counter(&self, name: &'static str) -> Counter {
        let mut counters = self.0.counters.lock().expect("metrics counters");
        let value = counters
            .entry(name)
            .or_insert_with(|| Arc::new(AtomicU64::new(0)));
        Counter {
            value: Arc::clone(value),
        }
    }

    pub fn gauge(&self, name: &'static str) -> Gauge {
        let mut gauges = self.0.gauges.lock().expect("metrics gauges");
        let value = gauges
            .entry(name)
            .or_insert_with(|| Arc::new(AtomicI64::new(0)));
        Gauge {
            value: Arc::clone(value),
        }
    }

    pub fn histogram(&self, name: &'static str) -> Histogram {
        let mut histograms = self.0.histograms.lock().expect("metrics histograms");
        let value = histograms
            .entry(name)
            .or_insert_with(|| Arc::new(HistogramState::default()));
        Histogram {
            value: Arc::clone(value),
        }
    }

    pub fn snapshot(&self) -> MetricsSnapshot {
        let counters = self
            .0
            .counters
            .lock()
            .expect("metrics counters")
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.load(Ordering::Relaxed)))
            .collect();
        let gauges = self
            .0
            .gauges
            .lock()
            .expect("metrics gauges")
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.load(Ordering::Relaxed)))
            .collect();
        let histograms = self
            .0
            .histograms
            .lock()
            .expect("metrics histograms")
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.snapshot()))
            .collect();
        MetricsSnapshot {
            counters,
            gauges,
            histograms,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Counter {
    value: Arc<AtomicU64>,
}

impl Counter {
    pub fn inc(&self) {
        self.add(1);
    }

    pub fn add(&self, amount: u64) {
        self.value.fetch_add(amount, Ordering::Relaxed);
    }

    pub fn get(&self) -> u64 {
        self.value.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Debug)]
pub struct Gauge {
    value: Arc<AtomicI64>,
}

impl Gauge {
    pub fn set(&self, value: i64) {
        self.value.store(value, Ordering::Relaxed);
    }

    pub fn add(&self, amount: i64) {
        self.value.fetch_add(amount, Ordering::Relaxed);
    }

    pub fn get(&self) -> i64 {
        self.value.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Debug)]
pub struct Histogram {
    value: Arc<HistogramState>,
}

impl Histogram {
    pub fn observe(&self, duration: Duration) {
        self.value
            .observe(duration.as_micros().min(u128::from(u64::MAX)) as u64);
    }

    pub fn observe_micros(&self, micros: u64) {
        self.value.observe(micros);
    }

    pub fn snapshot(&self) -> HistogramSnapshot {
        self.value.snapshot()
    }
}

#[derive(Debug, Default)]
struct HistogramState {
    count: AtomicU64,
    sum_micros: AtomicU64,
    overflow: AtomicU64,
    buckets: [AtomicU64; DURATION_BUCKETS_MICROS.len()],
}

impl HistogramState {
    fn observe(&self, micros: u64) {
        self.count.fetch_add(1, Ordering::Relaxed);
        self.sum_micros.fetch_add(micros, Ordering::Relaxed);
        match DURATION_BUCKETS_MICROS
            .iter()
            .position(|upper| micros <= *upper)
        {
            Some(index) => {
                self.buckets[index].fetch_add(1, Ordering::Relaxed);
            }
            None => {
                self.overflow.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    fn snapshot(&self) -> HistogramSnapshot {
        let mut cumulative = 0;
        let buckets = DURATION_BUCKETS_MICROS
            .iter()
            .zip(&self.buckets)
            .map(|(upper, count)| {
                cumulative += count.load(Ordering::Relaxed);
                HistogramBucket {
                    upper_micros: *upper,
                    count: cumulative,
                }
            })
            .collect();
        HistogramSnapshot {
            count: self.count.load(Ordering::Relaxed),
            sum_micros: self.sum_micros.load(Ordering::Relaxed),
            overflow: self.overflow.load(Ordering::Relaxed),
            buckets,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetricsSnapshot {
    pub counters: BTreeMap<String, u64>,
    pub gauges: BTreeMap<String, i64>,
    pub histograms: BTreeMap<String, HistogramSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistogramSnapshot {
    pub count: u64,
    pub sum_micros: u64,
    pub overflow: u64,
    pub buckets: Vec<HistogramBucket>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistogramBucket {
    pub upper_micros: u64,
    pub count: u64,
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/observability/src/metrics.rs"]
mod tests;
