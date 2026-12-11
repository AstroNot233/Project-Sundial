// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_network_spi::FetchError;

#[test]
fn a_retry_covers_only_the_unwritten_part_of_the_current_interval() {
    let mut queue = Schedule::default();
    let mut cooldown = None;
    for (end, limit) in [(10, 25), (50, 50)] {
        let result = CopyResult {
            end,
            limit,
            dispatched: true,
            result: Err(TransferError::Body(FetchError::Retryable(
                "interrupted".into(),
            ))),
        };
        queue
            .completed(
                &Attempts::default(),
                Work::fresh(ByteRange { start: 0, end: 100 }),
                result,
                &mut cooldown,
            )
            .unwrap();
    }
    assert_eq!(queue.unwritten(), 15);
    assert_eq!(
        queue.pending[0].work.interval(),
        ByteRange { start: 10, end: 25 }
    );
    assert!(cooldown.is_none());
}

#[test]
fn a_pause_requeues_only_the_unwritten_part_of_a_shortened_segment() {
    let mut queue = Schedule::default();
    let mut cooldown = None;
    let result = CopyResult {
        end: 10,
        limit: 25,
        dispatched: true,
        result: Err(TransferError::CoolingDown(429)),
    };
    queue
        .completed(
            &Attempts::default(),
            Work::fresh(ByteRange { start: 0, end: 100 }),
            result,
            &mut cooldown,
        )
        .unwrap();
    let resumed = queue.next().unwrap();
    assert_eq!(resumed.interval(), ByteRange { start: 10, end: 25 });
    assert!(resumed.is_recovery());
    assert!(matches!(cooldown, Some(TransferError::CoolingDown(429))));
}
