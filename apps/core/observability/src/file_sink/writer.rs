// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, SyncSender};
use std::time::{Duration, Instant};

use jiff::civil::Date;

use super::FileSinkConfig;
use super::counters::SinkCounters;
use super::record::{LogRecord, render};
use super::throttle::{Admission, Throttle};
use crate::cleanup::{ActiveFiles, CleanerTrigger, is_redirect};

const OPEN_RETRY_DELAY: Duration = Duration::from_secs(1);

pub(super) enum WriterCommand {
    Record(LogRecord),
    Flush(SyncSender<bool>),
    Shutdown(SyncSender<()>),
}

struct OpenFile {
    date: Date,
    path: PathBuf,
    file: File,
}

pub(super) struct WriterTask {
    config: FileSinkConfig,
    pid: u32,
    active: Arc<ActiveFiles>,
    counters: Arc<SinkCounters>,
    trigger: Option<CleanerTrigger>,
    files: HashMap<&'static str, OpenFile>,
    throttle: Throttle,
    root_ready: bool,
    retry_after: Option<Instant>,
    reported_error: bool,
}

impl WriterTask {
    pub fn new(
        config: FileSinkConfig,
        pid: u32,
        active: Arc<ActiveFiles>,
        counters: Arc<SinkCounters>,
        trigger: Option<CleanerTrigger>,
    ) -> Self {
        Self {
            config,
            pid,
            active,
            counters,
            trigger,
            files: HashMap::new(),
            throttle: Throttle::new(),
            root_ready: false,
            retry_after: None,
            reported_error: false,
        }
    }

    /// Handles one command. `false` tells the writer loop to stop.
    pub fn handle(&mut self, command: WriterCommand) -> bool {
        match command {
            WriterCommand::Record(record) => self.handle_record(record),
            WriterCommand::Flush(reply) => {
                self.flush_summary_records();
                let flushed = self.flush_files();
                let _ = reply.send(flushed);
            }
            WriterCommand::Shutdown(reply) => {
                self.flush_summary_records();
                self.flush_files();
                self.close_all();
                let _ = reply.send(());
                return false;
            }
        }
        true
    }

    fn handle_record(&mut self, record: LogRecord) {
        if !self.io_ready() {
            self.counters.dropped_io.fetch_add(1, Ordering::Relaxed);
            return;
        }
        match self.throttle.admit(record) {
            Admission::Write(record) => self.write(record),
            Admission::Suppressed => {
                self.counters.throttled.fetch_add(1, Ordering::Relaxed);
            }
            Admission::SummaryThenWrite(summary, record) => {
                self.write(summary);
                self.write(record);
            }
        }
    }

    fn write(&mut self, record: LogRecord) {
        let module = record.module;
        let date = record.timestamp.date();
        let mut rotated = false;
        if self.files.get(module).is_some_and(|open| open.date != date) {
            self.close_module(module);
            rotated = true;
        }
        if !self.files.contains_key(module)
            && let Err(error) = self.open(module, date)
        {
            self.report_error(&error);
            self.counters.dropped_io.fetch_add(1, Ordering::Relaxed);
            return;
        }
        if rotated && let Some(trigger) = &self.trigger {
            trigger.trigger_sweep();
        }
        let line = render(&record, &self.config, self.pid);
        let Some(open) = self.files.get_mut(module) else {
            return;
        };
        match open.file.write_all(line.as_bytes()) {
            Ok(()) => {
                self.counters.written.fetch_add(1, Ordering::Relaxed);
            }
            Err(error) => {
                self.report_error(&error);
                self.retry_after = Some(Instant::now() + OPEN_RETRY_DELAY);
                self.counters.dropped_io.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    fn open(&mut self, module: &'static str, date: Date) -> std::io::Result<()> {
        self.ensure_root()?;
        let directory = self.config.directory.join(module);
        fs::create_dir_all(&directory)?;
        let metadata = fs::symlink_metadata(&directory)?;
        if is_redirect(&metadata) || !metadata.is_dir() {
            return Err(std::io::Error::other("log module directory is redirected"));
        }
        let path = directory.join(format!("{}-{date}.log", self.config.process.prefix()));
        let file = self.active.open_and_track(&path, || {
            OpenOptions::new().create(true).append(true).open(&path)
        })?;
        self.files.insert(module, OpenFile { date, path, file });
        Ok(())
    }

    fn ensure_root(&mut self) -> std::io::Result<()> {
        if self.root_ready {
            return Ok(());
        }
        fs::create_dir_all(&self.config.directory)?;
        let metadata = fs::symlink_metadata(&self.config.directory)?;
        if is_redirect(&metadata) || !metadata.is_dir() {
            return Err(std::io::Error::other("log root is redirected"));
        }
        self.root_ready = true;
        Ok(())
    }

    fn io_ready(&mut self) -> bool {
        self.retry_after.is_none_or(|retry| Instant::now() >= retry)
    }

    fn close_module(&mut self, module: &'static str) {
        if let Some(open) = self.files.remove(module) {
            self.active.remove(&open.path);
        }
    }

    fn close_all(&mut self) {
        let modules: Vec<_> = self.files.keys().copied().collect();
        for module in modules {
            self.close_module(module);
        }
    }

    fn flush_summary_records(&mut self) {
        for summary in self.throttle.pending_summaries() {
            self.write(summary);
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

    fn report_error(&mut self, error: &std::io::Error) {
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
    loop {
        let Ok(command) = receiver.recv() else {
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
#[path = "../../../../../tests/apps/core/observability/src/file_sink/writer.rs"]
mod tests;
