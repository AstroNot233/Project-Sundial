// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, ProjectRef};
use rusqlite::{Connection, params};

use crate::Sha1;

use super::{IndexError, IndexSession, columns::project_ref};

impl IndexSession<'_> {
    /// Records exact cross-catalog matches found from identical file hashes.
    pub fn record_equivalences(
        &self,
        pairs: &[(ProjectRef, ProjectRef)],
    ) -> Result<usize, IndexError> {
        if !pairs.iter().all(|(modern, forge)| {
            ProjectRef::parse(modern.as_str()).as_ref() == Some(modern)
                && ProjectRef::parse(forge.as_str()).as_ref() == Some(forge)
                && modern.platform() == Some(Platform::Modrinth)
                && forge.platform() == Some(Platform::CurseForge)
        }) {
            return Err(IndexError::Incomplete);
        }
        self.write(|connection, now| Ok(store_pairs(connection, pairs, now)?))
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

fn store_pairs(
    connection: &Connection,
    pairs: &[(ProjectRef, ProjectRef)],
    now: i64,
) -> rusqlite::Result<usize> {
    let mut insert = connection.prepare_cached(
        "INSERT INTO project_equivalence (modrinth_ref, curseforge_ref, learned_at)
        SELECT ?1, ?2, ?3 WHERE NOT EXISTS (
            SELECT 1 FROM project_equivalence
            WHERE (modrinth_ref = ?1 AND curseforge_ref <> ?2)
               OR (curseforge_ref = ?2 AND modrinth_ref <> ?1)
        )
        ON CONFLICT (modrinth_ref, curseforge_ref) DO UPDATE SET learned_at = excluded.learned_at",
    )?;
    let mut inserted = 0;
    for (modern, forge) in pairs {
        inserted += insert.execute(params![modern.as_str(), forge.as_str(), now])?;
    }
    Ok(inserted)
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

#[cfg(test)]
#[path = "../../../../../../tests/backend/owners/content/content_index/src/index/equivalences.rs"]
mod tests;
