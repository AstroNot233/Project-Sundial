// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::ProjectRef;
use rusqlite::Connection;

use crate::Sha1;

use super::columns::project_ref;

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
