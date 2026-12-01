// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use rusqlite::{Connection, OptionalExtension};

use crate::ProjectRef;
use crate::clock::DAY;

use super::{IndexError, IndexSession, icons};

impl IndexSession<'_> {
    /// A daily cleanup of files absent for 90 days and unreachable metadata.
    pub fn collect(&self) -> Result<bool, IndexError> {
        self.write(|transaction, now| collect(transaction, now, self.icons()))
    }
}

fn collect(
    connection: &Connection,
    now: i64,
    icon_root: &std::path::Path,
) -> Result<bool, IndexError> {
    let last: Option<i64> = connection
        .prepare_cached("SELECT value FROM meta WHERE key = 'collected_at'")?
        .query_row([], |row| row.get(0))
        .optional()?;
    if last.is_some_and(|last| now.saturating_sub(last) < DAY) {
        return Ok(false);
    }
    connection
        .prepare_cached("DELETE FROM file WHERE seen_at <= ?1")?
        .execute([now.saturating_sub(90 * DAY)])?;
    connection.execute_batch(REACHABLE_PROJECTS)?;
    let mut statement = connection.prepare_cached("SELECT project_ref FROM project_icon WHERE project_ref NOT IN (SELECT project_ref FROM reachable_project)")?;
    let removed = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(statement);
    for project in removed {
        icons::remove(icon_root, &ProjectRef::stored(project))?;
    }
    connection.execute_batch(COLLECT)?;
    connection
        .prepare_cached("INSERT OR REPLACE INTO meta VALUES ('collected_at', ?1)")?
        .execute([now])?;
    Ok(true)
}

const REACHABLE_PROJECTS: &str = "
DELETE FROM file_lookup WHERE sha1 NOT IN (SELECT sha1 FROM file);
CREATE TEMP TABLE reachable_project AS SELECT DISTINCT project_ref FROM version
WHERE version_ref IN (SELECT version_ref FROM file_lookup WHERE version_ref IS NOT NULL);
";

const COLLECT: &str = "
DELETE FROM project WHERE project_ref NOT IN (SELECT project_ref FROM reachable_project);
DELETE FROM update_check WHERE project_ref NOT IN (SELECT project_ref FROM reachable_project);
DELETE FROM project_icon WHERE project_ref NOT IN (SELECT project_ref FROM reachable_project);
DROP TABLE reachable_project;
DELETE FROM version WHERE version_ref NOT IN (
    SELECT version_ref FROM file_lookup WHERE version_ref IS NOT NULL
    UNION SELECT latest_version_ref FROM project WHERE latest_version_ref IS NOT NULL
    UNION SELECT latest_version_ref FROM update_check WHERE latest_version_ref IS NOT NULL
);
DELETE FROM version_dependency WHERE version_ref NOT IN (SELECT version_ref FROM version);
";
