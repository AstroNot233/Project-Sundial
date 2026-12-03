// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::mpsc;

use super::*;

#[test]
fn app_exit_runs_worker_reaping_before_the_final_log_flush() {
    let (reaped, reaped_rx) = mpsc::channel();
    let reaper = std::thread::spawn(move || reaped.send(()).unwrap());
    let (flushed, flushed_rx) = mpsc::channel();

    finish_app_exit(Some(reaper), move || {
        assert_eq!(reaped_rx.try_recv(), Ok(()));
        flushed.send(()).unwrap();
    });

    assert_eq!(flushed_rx.try_recv(), Ok(()));
}
