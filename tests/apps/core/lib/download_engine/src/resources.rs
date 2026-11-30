// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU64;
use std::time::Duration;

use super::Bandwidth;

#[test]
fn simultaneous_reads_share_one_bandwidth_budget() {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(async {
            let rate = NonZeroU64::new(32 * 1024).unwrap();
            let started = tokio::time::Instant::now();
            let bandwidth = Bandwidth::new(Some(rate));

            futures::join!(bandwidth.acquire(4096), bandwidth.acquire(4096));

            assert!(started.elapsed() >= Duration::from_millis(250));
        });
}
