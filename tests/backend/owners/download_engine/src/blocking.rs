// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::thread;

use super::*;

#[test]
fn runs_off_the_runtime_thread() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let worker = runtime
        .block_on(blocking(|| Ok(thread::current().id())))
        .unwrap();
    assert_ne!(worker, thread::current().id());
}

#[test]
fn runs_inline_without_a_runtime() {
    let worker = futures::executor::block_on(blocking(|| Ok(thread::current().id()))).unwrap();
    assert_eq!(worker, thread::current().id());
}

#[test]
fn converts_a_blocking_panic_to_an_io_error() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let error = runtime
        .block_on(blocking::<()>(|| panic!("test panic")))
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Other);
}
