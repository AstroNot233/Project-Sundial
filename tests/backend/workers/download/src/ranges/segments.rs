// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn cut_is_proportional_and_keeps_both_parts_above_the_floor() {
    assert_eq!(cut(100, 1100, None, None, 100), Some(600));
    assert_eq!(cut(100, 1100, Some(100.0), Some(300.0), 100), Some(350));
    assert_eq!(cut(100, 1100, Some(50.0), Some(950.0), 200), Some(300));
    assert_eq!(cut(100, 1100, Some(400.0), Some(100.0), 100), None);
    assert_eq!(cut(100, 299, None, None, 100), None);
}

#[test]
fn ties_go_to_the_earliest_range_and_closed_segments_are_skipped() {
    let mut segments = Segments::new(20);
    let later = segments.start(
        ByteRange {
            start: 100,
            end: 200,
        },
        false,
    );
    segments.start(ByteRange { start: 0, end: 100 }, false);
    assert_eq!(
        segments.split(Instant::now()),
        Some(ByteRange {
            start: 50,
            end: 100
        })
    );
    later.finish(Ok(()));
    let earlier = &segments.running[1];
    assert_eq!(earlier.split(30), Some(ByteRange { start: 30, end: 50 }));
    assert_eq!(segments.split(Instant::now()), None);
}

#[test]
fn demand_uses_the_same_speed_floor_as_the_actual_split() {
    crate::retry_tests::paused(async {
        let now = Instant::now();
        let mut segments = Segments::new(100);
        let segment = segments.start(ByteRange { start: 0, end: 700 }, true);
        assert!(segments.can_split(now));
        segment.record_written_for_test(200);
        let sample = now + Duration::from_secs(1);
        assert!(!segments.can_split(sample));
        assert_eq!(segments.split(sample), None);
        let slower = now + Duration::from_secs(4);
        assert!(segments.can_split(slower));
        assert!(segments.split(slower).is_some());
    });
}
