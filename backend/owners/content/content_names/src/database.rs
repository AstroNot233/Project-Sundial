// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    fs::File,
    io::{self, BufRead, BufReader},
    path::Path,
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
        if version != 1 {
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
        let mut pairs = connection.prepare(
            "SELECT modrinth_ref, curseforge_ref, confidence FROM project_pair ORDER BY 1, 2",
        )?;
        let rows = pairs.query_map([], read_pair)?;
        for row in rows {
            let (modern, forge) = row?;
            let modern = ProjectRef::parse(&modern).ok_or(NameIndexError::InvalidData)?;
            let forge = ProjectRef::parse(&forge).ok_or(NameIndexError::InvalidData)?;
            index.add_pair(modern, forge)?;
        }
        Ok(index)
    }
}

fn read_pair(row: &rusqlite::Row<'_>) -> rusqlite::Result<(String, String)> {
    let confidence: i64 = row.get(2)?;
    if !matches!(confidence, 0 | 1) {
        return Err(rusqlite::Error::IntegralValueOutOfRange(2, confidence));
    }
    Ok((row.get(0)?, row.get(1)?))
}

pub(super) fn prepare_database(path: &Path) -> Result<(), NameIndexError> {
    let expected = env!("CONTENT_NAMES_VERSION");
    match File::open(path) {
        Ok(mut current) => {
            if digest(&mut current)? == expected {
                return Ok(());
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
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
