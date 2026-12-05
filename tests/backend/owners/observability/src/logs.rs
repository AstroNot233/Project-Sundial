// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io::{self, Write};
use std::sync::{Arc, Mutex, MutexGuard};

use tracing_subscriber::fmt::MakeWriter;

use super::*;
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

#[test]
fn reloading_the_filter_changes_accepted_events_and_keeps_the_old_one_on_error() {
    use tracing_subscriber::EnvFilter;
    use tracing_subscriber::registry::Registry;

    let buffer = Buffer::default();
    let (reload_layer, handle) =
        tracing_subscriber::reload::Layer::<EnvFilter, Registry>::new(EnvFilter::new("info"));
    let subscriber = tracing_subscriber::registry().with(reload_layer).with(
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(buffer.clone()),
    );
    tracing::subscriber::with_default(subscriber, || {
        tracing::debug!(target: "axlauncher", "hidden before reload");
        apply_filter(&handle, "debug").expect("valid reload");
        tracing::debug!(target: "axlauncher", "visible after reload");
        assert!(apply_filter(&handle, "axlauncher=verbose").is_err());
        tracing::debug!(target: "axlauncher", "still visible after failure");
    });

    let logs = String::from_utf8(buffer.0.lock().expect("log buffer").clone()).unwrap();
    assert!(!logs.contains("hidden before reload"));
    assert!(logs.contains("visible after reload"));
    assert!(logs.contains("still visible after failure"));
}

#[test]
fn global_file_sink_wrappers_flush_and_shut_down_once() {
    use tracing::level_filters::LevelFilter;

    let root = tempfile::tempdir().unwrap();
    let log_config = LogConfig {
        filter: "info".to_owned(),
        format: LogFormat::Text,
        ansi: false,
        output: LogOutput::File(crate::FileSinkConfig::main(root.path())),
    };
    init(log_config).expect("global logging");
    assert!(set_file_level(LevelFilter::WARN));
    tracing::info!("hidden info");
    tracing::warn!("visible warn");
    assert!(flush());
    let report = shutdown().expect("file sink report");
    assert!(!report.timed_out);
    assert_eq!(report.stats.written_records, 1);
    assert!(shutdown().is_none());

    let directory = root.path().join("app");
    let entry = std::fs::read_dir(directory)
        .expect("app log directory")
        .next()
        .expect("one app log file")
        .expect("read app log entry");
    let text = std::fs::read_to_string(entry.path()).expect("read app log");
    assert!(!text.contains("hidden info"));
    assert!(text.contains("visible warn"));
}

#[test]
fn stderr_and_file_degrades_when_the_file_sink_cannot_start() {
    let root = tempfile::tempdir().unwrap();
    let mut valid_console = LogConfig {
        filter: "info".to_owned(),
        format: LogFormat::Text,
        ansi: false,
        output: LogOutput::StderrAndFile(crate::FileSinkConfig::worker(
            root.path(),
            "app",
            "Bad Kind",
        )),
    };
    let (layer, handle) =
        build_file_layer_or_degrade(&mut valid_console).expect("console remains installable");
    assert!(layer.is_none());
    assert!(handle.is_none());
    assert!(matches!(valid_console.output, LogOutput::StderrAndFile(_)));

    let mut file_only = LogConfig {
        filter: "info".to_owned(),
        format: LogFormat::Json,
        ansi: true,
        output: LogOutput::File(crate::FileSinkConfig::worker(
            root.path(),
            "app",
            "Bad Kind",
        )),
    };
    let (layer, handle) =
        build_file_layer_or_degrade(&mut file_only).expect("worker diagnostics remain installable");
    assert!(layer.is_none());
    assert!(handle.is_none());
    assert_eq!(file_only.output, LogOutput::WorkerDiagnostics);
    assert_eq!(file_only.format, LogFormat::Text);
    assert!(!file_only.ansi);
}

#[test]
fn an_existing_subscriber_rejects_requested_file_logging() {
    let root = tempfile::tempdir().unwrap();
    let (_layer, handle) = tracing_subscriber::reload::Layer::<
        tracing_subscriber::EnvFilter,
        tracing_subscriber::registry::Registry,
    >::new(tracing_subscriber::EnvFilter::new("info"));
    let config = LogConfig {
        filter: "info".to_owned(),
        format: LogFormat::Text,
        ansi: false,
        output: LogOutput::File(crate::FileSinkConfig::main(root.path())),
    };
    assert!(existing_subscriber_result(&config, handle).is_err());
}
