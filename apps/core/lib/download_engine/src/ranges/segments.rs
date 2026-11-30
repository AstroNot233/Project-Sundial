// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;
use std::time::Duration;

use axlauncher_network_spi::ByteRange;
use tokio::time::Instant;

use crate::transfer::SegmentActivity;

const SEGMENT_TIME: Duration = Duration::from_secs(2);

pub(super) struct Segments {
    min_split: u64,
    running: Vec<Arc<SegmentActivity>>,
}

impl Segments {
    pub(super) fn new(min_split: u64) -> Self {
        Self {
            min_split,
            running: Vec::new(),
        }
    }

    pub(super) fn start(&mut self, interval: ByteRange, opened: bool) -> Arc<SegmentActivity> {
        let segment = Arc::new(SegmentActivity::new(interval, opened));
        self.running.push(segment.clone());
        segment
    }

    pub(super) fn finish(&mut self, segment: &Arc<SegmentActivity>) {
        self.running.retain(|other| !Arc::ptr_eq(other, segment));
    }

    pub(super) fn unwritten(&self) -> u64 {
        self.running.iter().map(|segment| segment.unwritten()).sum()
    }

    pub(super) fn can_split(&self, now: Instant) -> bool {
        self.running.iter().any(|segment| {
            let ByteRange { start, end } = segment.remaining();
            (end - start) / 2 >= split_minimum(self.min_split, segment.speed(now))
        })
    }

    pub(super) fn split(&self, now: Instant) -> Option<ByteRange> {
        let mut candidates: Vec<_> = self
            .running
            .iter()
            .map(|segment| {
                let range = segment.remaining();
                (segment, range, segment.speed(now))
            })
            .collect();
        let mut speeds: Vec<_> = candidates
            .iter()
            .filter_map(|(_, _, speed)| *speed)
            .collect();
        speeds.sort_by(f64::total_cmp);
        // Estimate unsampled segments using the same rate so their order follows size.
        let estimate = median(&speeds).unwrap_or(1.0);
        candidates.sort_by(|(_, a, v_a), (_, b, v_b)| {
            seconds(b, v_b.unwrap_or(estimate))
                .total_cmp(&seconds(a, v_a.unwrap_or(estimate)))
                .then(a.start.cmp(&b.start))
        });
        candidates.into_iter().find_map(|(segment, range, old)| {
            let new = median_peer(&speeds, old);
            let cut = cut(range.start, range.end, old, new, self.min_split)?;
            segment.split(cut)
        })
    }
}

fn seconds(range: &ByteRange, speed: f64) -> f64 {
    (range.end - range.start) as f64 / speed
}

fn median_peer(speeds: &[f64], old: Option<f64>) -> Option<f64> {
    let Some(old) = old else {
        return median(speeds);
    };
    let mut peers = speeds.to_vec();
    peers.remove(peers.partition_point(|&speed| speed < old));
    median(&peers).or(Some(old))
}

fn median(speeds: &[f64]) -> Option<f64> {
    let middle = speeds.len() / 2;
    let upper = *speeds.get(middle)?;
    Some(if speeds.len().is_multiple_of(2) {
        (speeds[middle - 1] + upper) / 2.0
    } else {
        upper
    })
}

fn split_minimum(minimum: u64, speed: Option<f64>) -> u64 {
    minimum.max((speed.unwrap_or(0.0) * SEGMENT_TIME.as_secs_f64()) as u64)
}

fn cut(from: u64, end: u64, old: Option<f64>, new: Option<f64>, minimum: u64) -> Option<u64> {
    let remaining = end - from;
    let minimum = split_minimum(minimum, old);
    if remaining / 2 < minimum {
        return None;
    }
    let share = old.zip(new).map_or(0.5, |(old, new)| old / (old + new));
    let left = (remaining as f64 * share) as u64;
    Some(from + left.clamp(minimum, remaining - minimum))
}

#[cfg(test)]
#[path = "../../../../../../tests/apps/core/lib/download_engine/src/ranges/segments.rs"]
mod tests;
