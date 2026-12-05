// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::ProjectRef;
use rusqlite::{Connection, params};

use crate::Sha1;

use super::{IndexError, IndexSession, columns::project_ref};

impl IndexSession<'_> {
    /// Provider projects associated with each installed file's SHA-1.
    pub fn project_identities(&self, hashes: &[Sha1]) -> Result<Vec<Vec<ProjectRef>>, IndexError> {
        let snapshot = self.connection.unchecked_transaction()?;
        let result = hashes
            .iter()
            .map(|hash| identities(&snapshot, hash))
            .collect::<Result<_, _>>()?;
        snapshot.commit()?;
        Ok(result)
    }

    /// Project pairs learned from provider matches for identical file bytes.
    pub fn learned_equivalences(&self) -> Result<Vec<(ProjectRef, ProjectRef)>, IndexError> {
        let mut query = self.connection.prepare_cached(
            "SELECT modrinth_ref, curseforge_ref FROM project_equivalence ORDER BY 1, 2",
        )?;
        let rows = query.query_map([], |row| Ok((project_ref(row, 0)?, project_ref(row, 1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub(super) fn learn_equivalences(
        &self,
        connection: &Connection,
        hash: &Sha1,
        now: i64,
    ) -> rusqlite::Result<()> {
        connection.prepare_cached("INSERT INTO project_equivalence (modrinth_ref, curseforge_ref, learned_at)
            SELECT modern.project_ref, forge.project_ref, ?2
            FROM file_lookup ml JOIN file_lookup cf USING (sha1)
            JOIN version modern ON modern.version_ref = ml.version_ref
            JOIN version forge ON forge.version_ref = cf.version_ref
            WHERE ml.sha1 = ?1 AND ml.platform = 'modrinth' AND cf.platform = 'curseforge'
            ON CONFLICT (modrinth_ref, curseforge_ref) DO UPDATE SET learned_at = excluded.learned_at")?
            .execute(params![hash.as_str(), now])?;
        Ok(())
    }
}

pub(super) fn identities(
    connection: &Connection,
    hash: &Sha1,
) -> rusqlite::Result<Vec<ProjectRef>> {
    let mut query = connection.prepare_cached(
        "SELECT DISTINCT version.project_ref
        FROM file_lookup JOIN version USING (version_ref)
        WHERE file_lookup.sha1 = ?1 ORDER BY version.project_ref",
    )?;
    query
        .query_map([hash.as_str()], |row| project_ref(row, 0))?
        .collect()
}
