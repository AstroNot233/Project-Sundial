use std::io::{self, Read};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use super::WorkerKind;

const MAX_LINE_BYTES: usize = 8 * 1024;
const READ_BUFFER_BYTES: usize = 1024;

pub(super) struct Drain {
    done: Mutex<bool>,
    finished: Condvar,
    kind: WorkerKind,
}

impl Drain {
    pub(super) fn spawn(
        stderr: impl Read + Send + 'static,
        kind: WorkerKind,
        pid: u32,
    ) -> Arc<Self> {
        let drain = Arc::new(Self {
            done: Mutex::new(false),
            finished: Condvar::new(),
            kind,
        });
        let finished = Arc::clone(&drain);
        std::thread::spawn(move || {
            forward(stderr, kind, pid);
            *finished
                .done
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
            finished.finished.notify_all();
        });
        drain
    }

    pub(super) fn wait(&self, timeout: Duration) -> bool {
        let done = self
            .done
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (done, _) = self
            .finished
            .wait_timeout_while(done, timeout, |done| !*done)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *done
    }

    pub(super) fn kind(&self) -> WorkerKind {
        self.kind
    }
}

pub(super) fn forward(mut stderr: impl Read, kind: WorkerKind, pid: u32) {
    if let Err(error) = read_lines(&mut stderr, |line, truncated| {
        let text = String::from_utf8_lossy(line);
        let text = text.trim();
        if !text.is_empty() {
            tracing::warn!(
                target: "axlauncher_worker::stderr",
                worker_kind = ?kind,
                worker_pid = pid,
                truncated,
                "embedded worker diagnostic: {text}"
            );
        }
    }) {
        eprintln!("Could not read embedded worker diagnostics: {error}");
    }
}

fn read_lines(mut input: impl Read, mut emit: impl FnMut(&[u8], bool)) -> io::Result<()> {
    let mut buffer = [0; READ_BUFFER_BYTES];
    let mut line = LineBuffer::default();
    loop {
        let read = input.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        for &byte in &buffer[..read] {
            line.push(byte, &mut emit);
        }
    }
    line.finish(&mut emit);
    Ok(())
}

#[derive(Default)]
struct LineBuffer {
    bytes: Vec<u8>,
    truncated: bool,
}

impl LineBuffer {
    fn push(&mut self, byte: u8, emit: &mut impl FnMut(&[u8], bool)) {
        if byte == b'\n' {
            self.flush(emit);
        } else {
            self.append(byte);
        }
    }

    fn append(&mut self, byte: u8) {
        if self.bytes.len() < MAX_LINE_BYTES {
            self.bytes.push(byte);
        } else {
            self.truncated = true;
        }
    }

    fn finish(&mut self, emit: &mut impl FnMut(&[u8], bool)) {
        if !self.bytes.is_empty() || self.truncated {
            self.flush(emit);
        }
    }

    fn flush(&mut self, emit: &mut impl FnMut(&[u8], bool)) {
        emit(&self.bytes, self.truncated);
        self.bytes.clear();
        self.truncated = false;
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/lib/src/client/diagnostics.rs"]
mod tests;
