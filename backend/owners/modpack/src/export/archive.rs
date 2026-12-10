// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! ZIP assembly shared by both pack formats.

use std::io::{self, Read, Seek, Write};

use zip::CompressionMethod;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::{ExportError, FileSource, PackLayout};

const MAX_ENTRIES: usize = 100_000;
const MAX_UNPACKED_BYTES: u64 = 32 * 1024 * 1024 * 1024;
const COPY_CHUNK: usize = 256 * 1024;
const PROGRESS_STEP: u64 = 64 * 1024 * 1024;
const COMPRESSED_EXTENSIONS: [&str; 12] = [
    "jar", "zip", "mrpack", "png", "jpg", "jpeg", "ogg", "m4a", "mp3", "webp", "lzma", "xz",
];

/// The bytes one archive write has stored so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExportProgress {
    pub written_files: usize,
    pub total_files: usize,
    pub written_bytes: u64,
    pub total_bytes: u64,
}

/// What one archive write produced.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExportReport {
    pub listed: usize,
    pub bundled: usize,
    pub bytes: u64,
}

pub(super) fn write<W: Write + Seek>(
    out: &mut W,
    layout: PackLayout,
    source: &mut dyn FileSource,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(ExportProgress),
) -> Result<ExportReport, ExportError> {
    let total_bytes: u64 = layout.bundled.iter().map(|file| file.size).sum();
    if layout.bundled.len() + 1 > MAX_ENTRIES {
        return Err(ExportError::TooLarge("archive entry"));
    }
    if total_bytes > MAX_UNPACKED_BYTES {
        return Err(ExportError::TooLarge("32 GiB of bundled files"));
    }
    let mut tracker = Tracker::new(cancel, progress, layout.bundled.len(), total_bytes);
    let mut archive = ZipWriter::new(out);
    let mut buffer = vec![0; COPY_CHUNK];
    for file in &layout.bundled {
        tracker.check_cancelled()?;
        archive.start_file(
            file.archive_path.as_str(),
            entry_options(&file.archive_path),
        )?;
        let mut input = source.open(&file.source_path)?;
        copy(&mut input, &mut archive, &mut buffer, &mut tracker)?;
        tracker.finish_file();
    }
    tracker.check_cancelled()?;
    archive.start_file(layout.manifest_name, entry_options(layout.manifest_name))?;
    archive.write_all(&layout.manifest)?;
    archive.finish()?;
    Ok(ExportReport {
        listed: layout.listed,
        bundled: tracker.finished_files,
        bytes: tracker.written_bytes,
    })
}

fn copy(
    input: &mut dyn Read,
    out: &mut impl Write,
    buffer: &mut [u8],
    tracker: &mut Tracker<'_, '_>,
) -> Result<u64, ExportError> {
    let mut copied = 0;
    loop {
        tracker.check_cancelled()?;
        let read = match input.read(buffer) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if read == 0 {
            return Ok(copied);
        }
        out.write_all(&buffer[..read])?;
        copied += read as u64;
        tracker.advance(read as u64);
    }
}

/// Compressed containers are stored so large packs spend no time deflating them.
fn entry_options(name: &str) -> SimpleFileOptions {
    let plain = name.strip_suffix(".disabled").unwrap_or(name);
    let extension = plain
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    let method = match extension.as_deref() {
        Some(extension) if COMPRESSED_EXTENSIONS.contains(&extension) => CompressionMethod::Stored,
        _ => CompressionMethod::Deflated,
    };
    SimpleFileOptions::default().compression_method(method)
}

struct Tracker<'a, 'b> {
    cancel: &'a dyn Fn() -> bool,
    progress: &'b mut dyn FnMut(ExportProgress),
    total_files: usize,
    total_bytes: u64,
    finished_files: usize,
    written_bytes: u64,
    reported_bytes: u64,
}

impl<'a, 'b> Tracker<'a, 'b> {
    fn new(
        cancel: &'a dyn Fn() -> bool,
        progress: &'b mut dyn FnMut(ExportProgress),
        total_files: usize,
        total_bytes: u64,
    ) -> Self {
        Self {
            cancel,
            progress,
            total_files,
            total_bytes,
            finished_files: 0,
            written_bytes: 0,
            reported_bytes: 0,
        }
    }

    fn check_cancelled(&self) -> Result<(), ExportError> {
        if (self.cancel)() {
            return Err(ExportError::Cancelled);
        }
        Ok(())
    }

    fn advance(&mut self, bytes: u64) {
        self.written_bytes += bytes;
        if self.written_bytes - self.reported_bytes >= PROGRESS_STEP {
            self.report();
        }
    }

    fn finish_file(&mut self) {
        self.finished_files += 1;
        self.report();
    }

    fn report(&mut self) {
        self.reported_bytes = self.written_bytes;
        (self.progress)(ExportProgress {
            written_files: self.finished_files,
            total_files: self.total_files,
            written_bytes: self.written_bytes,
            total_bytes: self.total_bytes,
        });
    }
}
