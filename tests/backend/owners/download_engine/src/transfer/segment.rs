// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn a_request_freezes_its_end_on_first_use() {
    let segment = SegmentActivity::new(ByteRange { start: 10, end: 50 }, false);
    assert_eq!(segment.split(40), Some(ByteRange { start: 40, end: 50 }));
    assert_eq!(segment.request(), ByteRange { start: 10, end: 40 });
    assert!(!segment.reached(40));
    assert_eq!(segment.split(30), Some(ByteRange { start: 30, end: 40 }));
    assert_eq!(segment.request(), ByteRange { start: 10, end: 40 });
    assert_eq!(segment.reserve(10, 30), Some(20));
    assert_eq!(segment.reserve(30, 1), None);
    assert_eq!(segment.split(25), None);
    assert!(segment.exceeds_request(10, 31));
    assert!(segment.reached(30));
    assert_eq!(segment.finish(Ok(())).limit, 30);
}
