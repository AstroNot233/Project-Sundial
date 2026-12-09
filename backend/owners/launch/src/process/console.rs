// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{exit::ExitFacts, lines::LineFramer, markers::ConsoleScanner};
use axlauncher_spi::GameObserver;
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::Mutex;

pub(super) struct Tee {
    pub facts: Arc<Mutex<ExitFacts>>,
    pub observer: Arc<dyn GameObserver>,
    framer: LineFramer,
    scanner: ConsoleScanner,
    stream: axlauncher_spi::game::Stream,
}

impl Tee {
    pub(super) fn new(
        facts: Arc<Mutex<ExitFacts>>,
        observer: Arc<dyn GameObserver>,
        stream: axlauncher_spi::game::Stream,
    ) -> Self {
        Self {
            facts,
            observer,
            stream,
            framer: LineFramer::default(),
            scanner: ConsoleScanner::default(),
        }
    }

    fn feed(&mut self, bytes: &[u8], finished: bool) {
        let mut observe = |line: &str| {
            observe_line(
                line,
                &mut self.scanner,
                &self.facts,
                self.observer.as_ref(),
                self.stream,
            )
        };
        self.framer.feed(bytes, &mut observe);
        if finished {
            self.framer.finish(observe);
        }
    }
}

fn observe_line(
    line: &str,
    scanner: &mut ConsoleScanner,
    shared: &Mutex<ExitFacts>,
    observer: &dyn GameObserver,
    stream: axlauncher_spi::game::Stream,
) {
    let fact = scanner.observe(line);
    let record = scanner.record(line, stream);
    let mut facts = shared
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(record) = record {
        facts.record(record);
    }
    if let Some(fact) = fact {
        facts.observe(fact, observer);
    }
}

const CHUNK_SIZE: usize = 8192;
const REDACTED: &[u8] = b"[redacted]";

/// Streams redacted bytes to the log, keeping possible token prefixes between reads.
pub(super) fn copy(
    mut stream: impl Read,
    sink: &Mutex<impl Write>,
    token: Option<&str>,
    mut tee: Option<Tee>,
) -> io::Result<()> {
    let token = token
        .filter(|token| !token.is_empty())
        .map_or(&[][..], str::as_bytes);
    let mut buffer = [0; CHUNK_SIZE];
    let mut pending = Vec::with_capacity(CHUNK_SIZE + token.len());
    loop {
        let count = stream.read(&mut buffer)?;
        pending.extend_from_slice(&buffer[..count]);
        let mut redacted = Vec::new();
        let written = write_chunk(&pending, token, count == 0, &mut redacted)?;
        if let Some(tee) = &mut tee {
            tee.feed(&redacted, count == 0);
        }
        let mut sink = sink
            .lock()
            .map_err(|_| io::Error::other("console log lock poisoned"))?;
        sink.write_all(&redacted)?;
        sink.flush()?;
        if count == 0 {
            return Ok(());
        }
        pending.drain(..written);
    }
}

fn write_chunk(
    bytes: &[u8],
    token: &[u8],
    finished: bool,
    sink: &mut impl Write,
) -> io::Result<usize> {
    if token.is_empty() {
        sink.write_all(bytes)?;
        return Ok(bytes.len());
    }
    let mut written = 0;
    while let Some(offset) = bytes[written..]
        .windows(token.len())
        .position(|candidate| candidate == token)
    {
        let start = written + offset;
        sink.write_all(&bytes[written..start])?;
        sink.write_all(REDACTED)?;
        written = start + token.len();
    }
    let end = if finished {
        bytes.len()
    } else {
        bytes.len().saturating_sub(token.len() - 1).max(written)
    };
    sink.write_all(&bytes[written..end])?;
    Ok(end)
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/launch/src/process/console.rs"]
mod tests;
