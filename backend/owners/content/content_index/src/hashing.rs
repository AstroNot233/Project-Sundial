// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::path::Path;
use std::time::SystemTime;

use axlauncher_mod_metadata::{FileDigest, Fingerprint, fingerprint_length};

use crate::Sha1;

const CHUNK_SIZE: usize = 256 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum HashError {
    #[error("file hashing was canceled")]
    Canceled,
    #[error("the file changed repeatedly during hashing")]
    Unstable,
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// A digest and metadata taken from a stable read of one file.
#[derive(Debug, PartialEq, Eq)]
pub struct HashedFile {
    pub sha1: Sha1,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub filtered_length: u64,
}

/// SHA-1 and both byte counts from a stable, cancellable read.
pub fn hash_file(path: &Path, canceled: impl Fn() -> bool) -> Result<HashedFile, HashError> {
    stable_read(path, &canceled, |file, buffer, stat, _| {
        let mut digest = FileDigest::default();
        let size = stream(file, buffer, &canceled, |chunk| digest.update(chunk))?;
        let digest = digest.finish();
        Ok((size == stat.size).then(|| HashedFile {
            sha1: parsed_sha1(&digest.sha1),
            size,
            modified: stat.modified,
            filtered_length: digest.filtered_length,
        }))
    })
}

/// The digests a pack manifest publishes, taken from one stable read.
#[derive(Debug, PartialEq, Eq)]
pub struct FullDigest {
    pub sha1: Sha1,
    pub sha512: String,
    pub size: u64,
    pub filtered_length: u64,
}

/// SHA-1, SHA-512 and both byte counts from a stable, cancellable read.
pub fn hash_file_full(path: &Path, canceled: impl Fn() -> bool) -> Result<FullDigest, HashError> {
    stable_read(path, &canceled, |file, buffer, stat, _| {
        let mut digest = FileDigest::with_sha512();
        let size = stream(file, buffer, &canceled, |chunk| digest.update(chunk))?;
        let digest = digest.finish();
        Ok((size == stat.size).then(|| FullDigest {
            sha1: parsed_sha1(&digest.sha1),
            sha512: digest.sha512.expect("the digest was built with SHA-512"),
            size,
            filtered_length: digest.filtered_length,
        }))
    })
}

fn parsed_sha1(value: &str) -> Sha1 {
    value.parse().expect("SHA-1 produces 40 hexadecimal digits")
}

/// Hashes an archive entry without extracting it to disk.
pub fn hash_reader(
    input: &mut dyn Read,
    canceled: impl Fn() -> bool,
) -> Result<(String, u64), HashError> {
    let mut buffer = vec![0; CHUNK_SIZE];
    let mut digest = FileDigest::default();
    let size = stream(input, &mut buffer, &canceled, |chunk| digest.update(chunk))?;
    Ok((digest.finish().sha1, size))
}

/// CurseForge's fingerprint, with a length pass only when needed.
pub fn fingerprint_file(
    path: &Path,
    filtered_length: Option<u64>,
    canceled: impl Fn() -> bool,
) -> Result<u32, HashError> {
    stable_read(path, &canceled, |file, buffer, stat, retry| {
        let length = match filtered_length.filter(|_| !retry) {
            Some(length) => Some(length),
            None => measure_fingerprint(file, buffer, &canceled, stat.size)?,
        };
        let Some(filtered_length) = length else {
            return Ok(None);
        };
        let mut fingerprint = Fingerprint::new(filtered_length);
        let mut actual_length = 0;
        let size = stream(file, buffer, &canceled, |chunk| {
            fingerprint.update(chunk);
            actual_length += fingerprint_length(chunk);
        })?;
        Ok((size == stat.size && actual_length == filtered_length).then(|| fingerprint.finish()))
    })
}

fn measure_fingerprint(
    file: &mut File,
    buffer: &mut [u8],
    canceled: &impl Fn() -> bool,
    expected_size: u64,
) -> Result<Option<u64>, HashError> {
    let mut length = 0;
    let size = stream(file, buffer, canceled, |chunk| {
        length += fingerprint_length(chunk)
    })?;
    if size != expected_size {
        return Ok(None);
    }
    file.rewind()?;
    Ok(Some(length))
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stat {
    size: u64,
    modified: Option<SystemTime>,
}

impl Stat {
    fn from_metadata(metadata: fs::Metadata) -> io::Result<Self> {
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected a regular content file",
            ));
        }
        Ok(Self {
            size: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
}

fn stable_read<T>(
    path: &Path,
    canceled: &impl Fn() -> bool,
    mut read: impl FnMut(&mut File, &mut [u8], Stat, bool) -> Result<Option<T>, HashError>,
) -> Result<T, HashError> {
    check_canceled(canceled)?;
    let mut buffer = vec![0; CHUNK_SIZE];
    for retry in [false, true] {
        check_canceled(canceled)?;
        let before = Stat::from_metadata(path.symlink_metadata()?)?;
        let mut file = axlauncher_storage::open_for_read(path)?;
        if Stat::from_metadata(file.metadata()?)? != before {
            continue;
        }
        let result = read(&mut file, &mut buffer, before, retry)?;
        if let Some(result) = result
            && Stat::from_metadata(file.metadata()?)? == before
            && Stat::from_metadata(path.symlink_metadata()?)? == before
        {
            return Ok(result);
        }
    }
    Err(HashError::Unstable)
}

fn stream(
    file: &mut dyn Read,
    buffer: &mut [u8],
    canceled: &impl Fn() -> bool,
    mut consume: impl FnMut(&[u8]),
) -> Result<u64, HashError> {
    let mut length = 0;
    loop {
        check_canceled(canceled)?;
        let read = match file.read(buffer) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if read == 0 {
            return Ok(length);
        }
        consume(&buffer[..read]);
        length += read as u64;
    }
}

fn check_canceled(canceled: &impl Fn() -> bool) -> Result<(), HashError> {
    if canceled() {
        return Err(HashError::Canceled);
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/content/content_index/src/hashing.rs"]
mod tests;
