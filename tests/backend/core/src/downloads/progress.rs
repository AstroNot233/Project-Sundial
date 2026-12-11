// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::atomic::Ordering;

use super::*;

#[test]
fn failed_and_retried_attempts_replace_their_in_flight_bytes() {
    let progress = Arc::new(TransferProgress::default());
    progress.set_expected(2, 12);
    let (first, first_bytes) = progress.begin(Some(8));
    let (second, second_bytes) = progress.begin(Some(4));
    first_bytes.store(11, Ordering::Relaxed);
    second_bytes.store(4, Ordering::Relaxed);
    assert_eq!(progress.snapshot().received, 12);
    first_bytes.store(2, Ordering::Relaxed);
    assert_eq!(progress.snapshot().received, 6);
    second.finish(true);
    first.finish(false);
    let snapshot = progress.snapshot();
    assert_eq!(snapshot.received, 4);
    assert_eq!(snapshot.expected_bytes, 12);
    assert_eq!(snapshot.done, 1);
    assert_eq!(snapshot.failed, 1);
}

#[test]
fn dropping_an_in_flight_request_removes_its_bytes() {
    let progress = Arc::new(TransferProgress::default());
    let (transfer, bytes) = progress.begin(None);
    bytes.store(16, Ordering::Relaxed);
    assert_eq!(progress.snapshot().received, 16);
    drop(transfer);
    assert_eq!(progress.snapshot().received, 0);
}
