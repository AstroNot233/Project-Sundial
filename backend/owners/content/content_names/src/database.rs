// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, Write},
    path::Path,
    time::UNIX_EPOCH,
};

use axlauncher_domain::content::ProjectRef;
use axlauncher_storage::AtomicFile;
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};
use xz2::read::XzDecoder;

use super::{NameIndex, Row};

#[derive(Debug, thiserror::Error)]
pub enum NameIndexError {
    #[error("content names cache lock is poisoned")]
    Lock,
    #[error(transparent)]
    Cache(#[from] io::Error),
    #[error(transparent)]
    CacheLock(#[from] axlauncher_storage::LockError),
    #[error("processed content names database is invalid: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("unsupported content names database schema version {0}")]
    Schema(u32),
    #[error("processed content names database contains invalid references")]
    InvalidData,
}

impl NameIndex {
    /// Opens a processed names database with read-only SQLite access.
    pub fn open(path: &Path) -> Result<Self, NameIndexError> {
        let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        Self::from_connection(&connection)
    }

    fn from_connection(connection: &Connection) -> Result<Self, NameIndexError> {
        let version: u32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version != 2 {
            return Err(NameIndexError::Schema(version));
        }
        let mut index = Self::default();
        let mut names = connection
            .prepare(
                "SELECT project.reference, name.zh, name.en, name.abbreviations,
                COALESCE((SELECT group_concat(tag.value, '|') FROM tag WHERE tag.name_id = name.id), '')
                FROM project JOIN name ON name.id = project.name_id ORDER BY project.reference",
            )?;
        let rows = names.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?;
        for row in rows {
            let (reference, zh, en, aliases, tags) = row?;
            let project = ProjectRef::parse(&reference).ok_or(NameIndexError::InvalidData)?;
            index.add_row(project, Row::new(zh, en, &aliases, &tags));
        }
        let mut pairs = connection
            .prepare("SELECT modrinth_ref, curseforge_ref FROM project_pair ORDER BY 1")?;
        let rows = pairs.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (modern, forge) = row?;
            let modern = ProjectRef::parse(&modern).ok_or(NameIndexError::InvalidData)?;
            let forge = ProjectRef::parse(&forge).ok_or(NameIndexError::InvalidData)?;
            index.add_pair(modern, forge)?;
        }
        Ok(index)
    }
}

/// Ensures the cached database matches the embedded one.
///
/// A stamp of the verified file's version, size and modification time lets
/// later starts skip hashing the whole database.
pub(super) fn prepare_database(path: &Path, stamp: &Path) -> Result<(), NameIndexError> {
    let expected = env!("CONTENT_NAMES_VERSION");
    let current = current_stamp(path, expected)?;
    if current.is_some() && read_stamp(stamp)? == current {
        return Ok(());
    }
    if !matches_digest(path, expected)? {
        extract(path, expected)?;
    }
    let Some(verified) = current_stamp(path, expected)? else {
        return Err(NameIndexError::InvalidData);
    };
    let mut output = AtomicFile::new(stamp)?;
    output.file().write_all(verified.as_bytes())?;
    output.commit(stamp)?;
    Ok(())
}

fn matches_digest(path: &Path, expected: &str) -> Result<bool, NameIndexError> {
    match File::open(path) {
        Ok(mut current) => Ok(digest(&mut current)? == expected),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn extract(path: &Path, expected: &str) -> Result<(), NameIndexError> {
    let compressed = include_bytes!(env!("CONTENT_NAMES_ARCHIVE"));
    let mut decoder = XzDecoder::new(compressed.as_slice());
    let mut output = AtomicFile::new(path)?;
    io::copy(&mut decoder, output.file())?;
    if digest(output.rewind()?)? != expected {
        return Err(NameIndexError::InvalidData);
    }
    output.file().sync_all()?;
    output.commit(path)?;
    Ok(())
}

/// The identity a verified database keeps until it is replaced or edited.
pub(super) fn current_stamp(path: &Path, version: &str) -> io::Result<Option<String>> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let modified = metadata
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    Ok(Some(format!(
        "{version}	{}	{modified}
",
        metadata.len()
    )))
}

fn read_stamp(stamp: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(stamp) {
        Ok(stamp) => Ok(Some(stamp)),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::InvalidData
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

fn digest(source: &mut File) -> io::Result<String> {
    let mut reader = BufReader::new(source);
    let mut digest = Sha256::new();
    loop {
        let bytes = reader.fill_buf()?;
        if bytes.is_empty() {
            break;
        }
        digest.update(bytes);
        let len = bytes.len();
        reader.consume(len);
    }
    Ok(hex::encode(digest.finalize()))
}
