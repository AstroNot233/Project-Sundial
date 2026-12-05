// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashMap;
use std::io::{self, Write};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cap_std::fs::File;
use jiff::civil::Date;

use super::FileSinkConfig;
use super::counters::SinkCounters;
use super::record::{LogRecord, render};
use super::throttle::Throttle;
use crate::cleanup::{ActiveFiles, CleanerTrigger, LogMetrics};
use crate::log_fs::{FileIdentity, LogRoot, open_log_file};
use crate::log_name::daily_file_name;

const OPEN_RETRY_DELAY: Duration = Duration::from_secs(1);

pub(super) type WriterSender = Arc<Mutex<Option<SyncSender<WriterCommand>>>>;

pub(super) enum WriterCommand {
    Record(LogRecord),
    Flush(SyncSender<bool>),
    Shutdown(SyncSender<()>),
}

struct OpenFile {
    date: Date,
    identity: FileIdentity,
    file: File,
}

pub(super) struct WriterTask {
    config: FileSinkConfig,
    pid: u32,
    active: Arc<ActiveFiles>,
    counters: Arc<SinkCounters>,
    metrics: LogMetrics,
    trigger: CleanerTrigger,
    root: Option<LogRoot>,
    files: HashMap<&'static str, OpenFile>,
    throttle: Throttle,
    retry_after: Option<Instant>,
    reported_error: bool,
    dropped_since_flush: bool,
}

impl WriterTask {
    pub fn new(
        config: FileSinkConfig,
        pid: u32,
        active: Arc<ActiveFiles>,
        counters: Arc<SinkCounters>,
        trigger: CleanerTrigger,
        metrics: LogMetrics,
    ) -> Self {
        Self {
            config,
            pid,
            active,
            counters,
            metrics,
            trigger,
            root: None,
            files: HashMap::new(),
            throttle: Throttle::new(),
            retry_after: None,
            reported_error: false,
            dropped_since_flush: false,
        }
    }

    /// Handles one command. `false` tells the writer loop to stop.
    pub fn handle(&mut self, command: WriterCommand) -> bool {
        match command {
            WriterCommand::Record(record) => self.handle_record(record),
            WriterCommand::Flush(reply) => {
                let clean = self.flush_records();
                self.dropped_since_flush = reply.send(clean).is_err() && !clean;
            }
            WriterCommand::Shutdown(reply) => {
                self.flush_on_shutdown();
                self.close_all();
                let _ = reply.send(());
                return false;
            }
        }
        true
    }

    fn handle_record(&mut self, record: LogRecord) {
        if self.retry_after.is_some_and(|retry| Instant::now() < retry) {
            self.record_io_drop();
            return;
        }
        let admission = self.throttle.admit(record);
        for summary in admission.summaries {
            self.write(summary);
        }
        let Some(record) = admission.record else {
            self.counters.throttled.fetch_add(1, Ordering::Relaxed);
            self.metrics.record_throttled();
            return;
        };
        self.write(record);
    }

    fn write(&mut self, record: LogRecord) {
        let module = record.module;
        if record.summary && self.files.contains_key(module) {
            self.write_line(module, record);
            return;
        }
        let date = record.timestamp.date();
        if self.files.get(module).is_some_and(|open| open.date != date) {
            self.close_module(module);
            self.trigger.trigger_sweep();
        }
        if !self.files.contains_key(module)
            && let Err(error) = self.open(module, date)
        {
            self.report_error(&error);
            self.record_io_drop();
            return;
        }
        self.write_line(module, record);
    }

    fn write_line(&mut self, module: &'static str, record: LogRecord) {
        let line = render(&record, &self.config, self.pid);
        let Some(open) = self.files.get_mut(module) else {
            return;
        };
        match open.file.write_all(line.as_bytes()) {
            Ok(()) => {
                self.counters.written.fetch_add(1, Ordering::Relaxed);
                self.metrics.record_written();
            }
            Err(error) => {
                self.report_error(&error);
                self.close_module(module);
                self.record_io_drop();
            }
        }
    }

    fn open(&mut self, module: &'static str, date: Date) -> io::Result<()> {
        let directory = self.ensure_root()?.ensure_module(module)?;
        let name = daily_file_name(&self.config.process.prefix(), date);
        let (file, identity) = self
            .active
            .open_and_track(|| open_log_file(&directory, &name))?;
        self.files.insert(
            module,
            OpenFile {
                date,
                identity,
                file,
            },
        );
        Ok(())
    }

    fn ensure_root(&mut self) -> io::Result<&LogRoot> {
        if let Some(root) = &self.root
            && root.is_removed()?
        {
            self.close_all();
        }
        if self.root.is_none() {
            self.root = Some(LogRoot::ensure(&self.config.directory)?);
        }
        Ok(self.root.as_ref().expect("root is initialized"))
    }

    fn close_module(&mut self, module: &'static str) {
        if let Some(open) = self.files.remove(module) {
            drop(open.file);
            self.active.remove(open.identity);
        }
    }

    fn close_all(&mut self) {
        for open in self.files.drain().map(|(_, open)| open) {
            drop(open.file);
            self.active.remove(open.identity);
        }
        self.root = None;
    }

    fn flush_records(&mut self) -> bool {
        for summary in self.throttle.pending_summaries() {
            self.write(summary);
        }
        let flushed = self.flush_files();
        flushed && !self.dropped_since_flush
    }

    fn flush_on_shutdown(&mut self) {
        if !self.flush_records() {
            self.metrics.record_flush_failure();
        }
    }

    fn flush_files(&mut self) -> bool {
        let errors: Vec<_> = self
            .files
            .values_mut()
            .filter_map(|open| open.file.flush().err())
            .collect();
        if !errors.is_empty() {
            self.reported_error = true;
        }
        for error in &errors {
            eprintln!("axlauncher file logging: flush failed: {error}");
        }
        errors.is_empty()
    }

    fn record_io_drop(&mut self) {
        self.dropped_since_flush = true;
        self.counters.dropped_io.fetch_add(1, Ordering::Relaxed);
        self.metrics.record_io_drop();
    }

    fn report_error(&mut self, error: &io::Error) {
        self.retry_after = Some(Instant::now() + OPEN_RETRY_DELAY);
        if !self.reported_error {
            self.reported_error = true;
            eprintln!("axlauncher file logging unavailable: {error}");
        }
    }

    fn mark_dead(&self) {
        self.counters.dead.store(true, Ordering::Relaxed);
    }
}

impl Drop for WriterTask {
    fn drop(&mut self) {
        self.close_all();
    }
}

pub(super) fn run(receiver: Receiver<WriterCommand>, mut task: WriterTask) {
    super::mark_writer_thread();
    loop {
        let Ok(command) = receiver.recv() else {
            task.flush_records();
            return;
        };
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| task.handle(command)));
        match result {
            Ok(true) => {}
            Ok(false) => return,
            Err(_) => {
                task.mark_dead();
                eprintln!("axlauncher file logging: writer stopped after an internal panic");
                return;
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/observability/src/file_sink/writer.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/observability/src/file_sink/writer/paths.rs"]
mod path_tests;
