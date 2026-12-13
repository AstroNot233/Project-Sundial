// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, VersionRef};
use rusqlite::{Connection, Row};

use crate::{CatalogMatch, FileRecord, IndexError, IndexSession, ProviderMatches, Sha1};

use super::{project_ref, version_ref};

impl IndexSession<'_> {
    /// Each provider's cached version for each input hash, in input order.
    pub fn provider_matches(&self, hashes: &[Sha1]) -> Result<Vec<ProviderMatches>, IndexError> {
        let snapshot = self.connection.unchecked_transaction()?;
        let matches = hashes
            .iter()
            .map(|hash| provider_matches(&snapshot, hash))
            .collect::<rusqlite::Result<_>>()?;
        snapshot.commit()?;
        Ok(matches)
    }
}

fn provider_matches(connection: &Connection, hash: &Sha1) -> rusqlite::Result<ProviderMatches> {
    let mut query = connection.prepare_cached(
        "SELECT lookup.version_ref, version.project_ref, file.sha1, file.sha512, file.url
        FROM file_lookup lookup JOIN version USING (version_ref)
        LEFT JOIN version_file file
            ON file.version_ref = lookup.version_ref AND file.sha1 = lookup.sha1
        WHERE lookup.sha1 = ?1",
    )?;
    let rows = query.query_map([hash.as_str()], |row| {
        Ok(CatalogMatch {
            version: version_ref(row, 0)?.ok_or(rusqlite::Error::InvalidQuery)?,
            project: project_ref(row, 1)?,
            file: file(row, 2)?,
        })
    })?;
    let mut matches = ProviderMatches::default();
    for row in rows {
        let matched = row?;
        match matched.version.platform() {
            Some(Platform::Modrinth) => matches.modrinth = Some(matched),
            Some(Platform::CurseForge) => matches.curseforge = Some(matched),
            None => {}
        }
    }
    Ok(matches)
}

/// The downloadable files the catalog lists for one version.
pub(super) fn version_files(
    connection: &Connection,
    version: &VersionRef,
) -> rusqlite::Result<Vec<FileRecord>> {
    let mut query = connection.prepare_cached(
        "SELECT sha1, sha512, url FROM version_file WHERE version_ref = ?1 ORDER BY sha1",
    )?;
    query
        .query_map([version.as_str()], |row| file(row, 0))?
        .filter_map(Result::transpose)
        .collect()
}

/// A file from three columns starting at `first`, absent when its digest is null.
fn file(row: &Row<'_>, first: usize) -> rusqlite::Result<Option<FileRecord>> {
    let Some(sha1) = row.get::<_, Option<String>>(first)? else {
        return Ok(None);
    };
    let sha1 = sha1.parse().map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            first,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })?;
    Ok(Some(FileRecord {
        sha1,
        sha512: row.get(first + 1)?,
        url: row.get(first + 2)?,
    }))
}
