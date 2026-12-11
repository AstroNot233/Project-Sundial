// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use axlauncher_storage::AtomicFile;

use crate::{ContentPath, Sha1};

const HEADER: &str = "axlcache\t1\t";
const RACY_WINDOW_NS: i64 = 2_000_000_000;

/// File metadata used to decide whether a cached hash can be reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct FileStamp {
    pub size: u64,
    pub mtime_ns: i64,
}

/// A file on disk whose hash can be computed separately from its inventory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheRow {
    pub stamp: FileStamp,
    pub sha1: Option<Sha1>,
}

/// The last persisted per-instance inventory.
#[derive(Debug, Default)]
pub struct Cache {
    written_at: i64,
    rows: BTreeMap<ContentPath, CacheRow>,
}

impl Cache {
    /// A missing file or unrecognized header describes an empty inventory.
    pub fn read(path: &Path) -> io::Result<Self> {
        let file = match open_cache(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        decode(BufReader::new(file))
    }

    pub fn entries(&self) -> impl Iterator<Item = (&ContentPath, &CacheRow)> {
        self.rows.iter()
    }

    pub fn get(&self, path: &ContentPath) -> Option<&CacheRow> {
        self.rows.get(path)
    }

    pub(crate) fn is_racy(&self, stamp: FileStamp) -> bool {
        stamp.mtime_ns <= self.written_at
            && self.written_at.saturating_sub(stamp.mtime_ns) < RACY_WINDOW_NS
    }

    /// Moves one row to a renamed path, keeping its stamp and hash.
    ///
    /// A rename keeps size and modification time, so the row still describes
    /// the file. Keeping the original write time keeps racy rows racy.
    /// The caller holds the profile writer lock and checks the instance identity.
    pub fn save_renamed(
        &self,
        path: &Path,
        from: &ContentPath,
        to: ContentPath,
    ) -> io::Result<bool> {
        let mut rows = self.rows.clone();
        let Some(row) = rows.remove(from) else {
            return Ok(false);
        };
        rows.insert(to, row);
        self.save(path, &rows, self.written_at, false)
    }

    /// An unchanged inventory needs a write only after a racy hash was verified.
    /// The caller holds the profile writer lock and checks the instance identity.
    pub fn save(
        &self,
        path: &Path,
        rows: &BTreeMap<ContentPath, CacheRow>,
        written_at: i64,
        reverified: bool,
    ) -> io::Result<bool> {
        if !reverified && &self.rows == rows {
            return Ok(false);
        }
        let mut stage = AtomicFile::new(path)?;
        stage
            .file()
            .write_all(encode(rows, written_at).as_bytes())?;
        stage.commit(path)?;
        Ok(true)
    }
}

fn open_cache(path: &Path) -> io::Result<File> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid content cache file",
        ));
    }
    File::open(path)
}

pub fn unix_nanos(time: SystemTime) -> Option<i64> {
    let nanos = match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => i128::try_from(duration.as_nanos()).ok()?,
        Err(error) => -i128::try_from(error.duration().as_nanos()).ok()?,
    };
    nanos.try_into().ok()
}

fn decode(mut reader: impl BufRead) -> io::Result<Cache> {
    let mut line = Vec::new();
    reader.read_until(b'\n', &mut line)?;
    let Some(written_at) = line_text(&line)
        .and_then(|line| line.strip_prefix(HEADER))
        .and_then(|time| time.parse().ok())
    else {
        return Ok(Cache::default());
    };
    let mut rows = BTreeMap::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if let Some((path, row)) = line_text(&line).and_then(decode_row) {
            rows.entry(path).or_insert(row);
        }
    }
    Ok(Cache { written_at, rows })
}

fn line_text(bytes: &[u8]) -> Option<&str> {
    let line = std::str::from_utf8(bytes).ok()?;
    Some(line.strip_suffix('\n').unwrap_or(line))
}

fn decode_row(line: &str) -> Option<(ContentPath, CacheRow)> {
    let mut fields = line.split('\t');
    let path = ContentPath::new(unescape(fields.next()?)?).ok()?;
    let size = fields.next()?.parse().ok()?;
    let mtime_ns = fields.next()?.parse().ok()?;
    let sha1 = match fields.next()? {
        "" => None,
        value => Some(value.parse().ok()?),
    };
    if fields.next().is_some() {
        return None;
    }
    Some((
        path,
        CacheRow {
            stamp: FileStamp { size, mtime_ns },
            sha1,
        },
    ))
}

fn encode(rows: &BTreeMap<ContentPath, CacheRow>, written_at: i64) -> String {
    let mut text = format!("{HEADER}{written_at}\n");
    for (path, row) in rows {
        for character in path.as_str().chars() {
            match character {
                '\\' => text.push_str("\\\\"),
                '\t' => text.push_str("\\t"),
                '\n' => text.push_str("\\n"),
                '\r' => text.push_str("\\r"),
                value => text.push(value),
            }
        }
        let hash = row.sha1.as_ref().map_or("", Sha1::as_str);
        writeln!(text, "\t{}\t{}\t{hash}", row.stamp.size, row.stamp.mtime_ns)
            .expect("writing to a String is infallible");
    }
    text
}

fn unescape(path: &str) -> Option<String> {
    let mut decoded = String::with_capacity(path.len());
    let mut characters = path.chars();
    while let Some(character) = characters.next() {
        let decoded_character = match character {
            '\\' => match characters.next()? {
                '\\' => '\\',
                't' => '\t',
                'n' => '\n',
                'r' => '\r',
                _ => return None,
            },
            '\r' => return None,
            value => value,
        };
        decoded.push(decoded_character);
    }
    Some(decoded)
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/content/content_index/src/cache.rs"]
mod tests;
