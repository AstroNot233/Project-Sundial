// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use rusqlite::{Connection, TransactionBehavior};

const VERSION: i64 = 5;

pub(super) fn ensure(mut connection: Connection) -> rusqlite::Result<Connection> {
    let mode: String = connection.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    if mode != "wal" {
        connection.pragma_update(None, "journal_mode", "WAL")?;
    }
    ensure_version(&mut connection)?;
    Ok(connection)
}

fn ensure_version(connection: &mut Connection) -> rusqlite::Result<()> {
    if version(connection)? == VERSION {
        return Ok(());
    }
    let write = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    match version(&write)? {
        VERSION => return write.commit(),
        0 => (),
        _ => clear(&write)?,
    }
    write.execute_batch(SCHEMA)?;
    write.pragma_update(None, "user_version", VERSION)?;
    write.commit()
}

fn version(connection: &Connection) -> rusqlite::Result<i64> {
    connection.pragma_query_value(None, "user_version", |row| row.get(0))
}

fn clear(connection: &Connection) -> rusqlite::Result<()> {
    let mut statement = connection.prepare("SELECT type, name FROM sqlite_schema WHERE substr(name, 1, 7) <> 'sqlite_' ORDER BY CASE type WHEN 'table' THEN 1 ELSE 0 END")?;
    let objects = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(statement);
    for (kind, name) in objects {
        if matches!(kind.as_str(), "table" | "view" | "index" | "trigger") {
            let name = name.replace('"', "\"\"");
            connection.execute_batch(&format!("DROP {kind} IF EXISTS \"{name}\";"))?;
        }
    }
    Ok(())
}

const SCHEMA: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE file (sha1 TEXT PRIMARY KEY, fingerprint INTEGER, seen_at INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE file_lookup (
    sha1 TEXT NOT NULL, platform TEXT NOT NULL, version_ref TEXT, checked_at INTEGER NOT NULL,
    expires_at INTEGER, PRIMARY KEY (sha1, platform)
) WITHOUT ROWID;
CREATE TABLE version (
    version_ref TEXT PRIMARY KEY, project_ref TEXT NOT NULL, label TEXT NOT NULL,
    channel TEXT NOT NULL, published_at INTEGER NOT NULL, primary_sha1 TEXT, file_name TEXT,
    loaders TEXT NOT NULL, game_versions TEXT NOT NULL, fetched_at INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX version_project ON version(project_ref);
CREATE TABLE version_dependency (version_ref TEXT NOT NULL, project_ref TEXT, dependency_version_ref TEXT, kind INTEGER NOT NULL);
CREATE INDEX version_dependency_version ON version_dependency(version_ref);
CREATE INDEX version_dependency_project ON version_dependency(project_ref);
CREATE TABLE project_equivalence (
    modrinth_ref TEXT NOT NULL, curseforge_ref TEXT NOT NULL, learned_at INTEGER NOT NULL,
    PRIMARY KEY (modrinth_ref, curseforge_ref)
) WITHOUT ROWID;
CREATE TABLE project (
    project_ref TEXT PRIMARY KEY, slug TEXT NOT NULL, name TEXT NOT NULL, authors TEXT NOT NULL,
    icon_url TEXT, latest_version_ref TEXT, fetched_at INTEGER NOT NULL, expires_at INTEGER NOT NULL
) WITHOUT ROWID;
CREATE TABLE project_icon (
    project_ref TEXT PRIMARY KEY, source_url TEXT NOT NULL, extension TEXT, fetched_at INTEGER NOT NULL
) WITHOUT ROWID;
CREATE TABLE update_check (
    project_ref TEXT NOT NULL, target TEXT NOT NULL, installed_sha1 TEXT NOT NULL, latest_version_ref TEXT,
    checked_at INTEGER NOT NULL, expires_at INTEGER NOT NULL, PRIMARY KEY (project_ref, target, installed_sha1)
) WITHOUT ROWID;
";
