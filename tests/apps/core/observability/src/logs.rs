// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io::{self, Write};
use std::sync::{Arc, Mutex, MutexGuard};

use tracing_subscriber::fmt::MakeWriter;

use crate::{Secret, redact_url};

#[derive(Clone, Default)]
struct Buffer(Arc<Mutex<Vec<u8>>>);

struct BufferWriter<'a>(MutexGuard<'a, Vec<u8>>);

impl Write for BufferWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Buffer {
    type Writer = BufferWriter<'a>;

    fn make_writer(&'a self) -> Self::Writer {
        BufferWriter(self.0.lock().expect("log buffer"))
    }
}

#[test]
fn structured_logs_redact_secret_values_and_url_credentials() {
    let buffer = Buffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(buffer.clone())
        .finish();
    let url = "https://user:url-credential-fixture@example.com/path?api_key=query-value";
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!(
            secret = %Secret::new("token-value"),
            url = %redact_url(url),
            "redaction fixture"
        );
    });

    let logs = String::from_utf8(buffer.0.lock().expect("log buffer").clone()).unwrap();
    assert!(logs.contains("[REDACTED]"));
    assert!(logs.contains("https://example.com"));
    assert!(!logs.contains("token-value"));
    assert!(!logs.contains("url-credential-fixture"));
    assert!(!logs.contains("user"));
    assert!(!logs.contains("query-value"));
    assert!(!logs.contains("api_key"));
}
