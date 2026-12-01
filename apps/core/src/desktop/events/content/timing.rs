// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fmt;
use std::sync::OnceLock;
use std::time::Instant;

use axlauncher_event::EventId;

fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var_os("AXLAUNCHER_CONTENT_TIMING").is_some_and(|value| value == "1")
    })
}

pub(super) fn record(ticket: EventId, phase: &str, start: Instant, detail: fmt::Arguments<'_>) {
    if enabled() {
        eprintln!(
            "[content-timing] ticket={ticket:?} phase={phase} elapsed_ms={} {detail}",
            start.elapsed().as_millis()
        );
    }
}

pub(super) async fn provider<R, E>(
    phase: &str,
    items: usize,
    request: impl Future<Output = Result<R, E>>,
) -> Result<R, E> {
    if !enabled() {
        return request.await;
    }
    let start = Instant::now();
    let result = request.await;
    eprintln!(
        "[content-timing] thread={:?} phase={phase} elapsed_ms={} items={items} ok={}",
        std::thread::current().id(),
        start.elapsed().as_millis(),
        result.is_ok()
    );
    result
}
