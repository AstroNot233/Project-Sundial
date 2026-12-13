// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::Platform;
use rusqlite::Connection;

use crate::{CatalogMatch, IndexError, IndexSession, ProviderMatches, Sha1};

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
        "SELECT lookup.version_ref, version.project_ref
        FROM file_lookup lookup JOIN version USING (version_ref)
        WHERE lookup.sha1 = ?1",
    )?;
    let rows = query.query_map([hash.as_str()], |row| {
        Ok(CatalogMatch {
            version: version_ref(row, 0)?.ok_or(rusqlite::Error::InvalidQuery)?,
            project: project_ref(row, 1)?,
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
