// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axlauncher_storage::AtomicFile;
use bytes::Bytes;
use tokio::sync::Mutex;

use crate::blocking::blocking;
use crate::resources::Lease;

pub(crate) struct Stage {
    file: Arc<Mutex<File>>,
    written: Arc<AtomicU64>,
}

impl Stage {
    pub(crate) async fn create(destination: &Path) -> io::Result<AtomicFile> {
        let destination = destination.to_owned();
        blocking(move || AtomicFile::new(&destination)).await
    }

    pub(crate) fn new(staging: &mut AtomicFile, written: &Arc<AtomicU64>) -> io::Result<Self> {
        Ok(Self {
            file: Arc::new(Mutex::new(staging.file().try_clone()?)),
            written: Arc::clone(written),
        })
    }

    pub(crate) async fn write(
        &self,
        position: u64,
        bytes: Bytes,
        buffer: Arc<Lease>,
        written: Arc<AtomicU64>,
    ) -> io::Result<()> {
        let mut file = self.file.clone().lock_owned().await;
        let total = self.written.clone();
        blocking(move || {
            let _buffer = buffer;
            file.seek(SeekFrom::Start(position))?;
            file.write_all(&bytes)?;
            written.store(position + bytes.len() as u64, Ordering::Relaxed);
            total.fetch_add(bytes.len() as u64, Ordering::Relaxed);
            Ok(())
        })
        .await
    }

    pub(crate) async fn drain(&self) {
        // A paused range can drop its future while the blocking write still owns the lock.
        drop(self.file.lock().await);
    }
}
