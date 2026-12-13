// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::Duration;

use super::*;

#[test]
fn cache_creates_wal_schema_and_recreates_unknown_versions() {
    let (root, index, _) = fixture();
    let path = DataDir::isolated(root.path()).unwrap();
    std::fs::create_dir_all(path.path(DataPath::ContentIndex).parent().unwrap()).unwrap();
    let connection = Connection::open(path.path(DataPath::ContentIndex)).unwrap();
    connection.execute_batch("CREATE TABLE extra(x); CREATE VIEW extra_view AS SELECT * FROM extra; PRAGMA user_version = 12;").unwrap();
    drop(connection);
    let connection = index.session().unwrap().connection;
    let mode: String = connection
        .pragma_query_value(None, "journal_mode", |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 7);
    let remaining: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name LIKE 'extra%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(remaining, 0);
}

#[test]
fn version_five_rebuild_removes_unconfirmed_project_equivalences() {
    let (root, index, _) = fixture();
    let data = DataDir::isolated(root.path()).unwrap();
    let path = data.path(DataPath::ContentIndex);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let connection = Connection::open(path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE meta(key TEXT, value INTEGER);
         INSERT INTO meta VALUES ('old', 1);
         CREATE TABLE project_equivalence (modrinth_ref TEXT, curseforge_ref TEXT);
         INSERT INTO project_equivalence VALUES ('modrinth:old', 'curseforge:42');
         PRAGMA user_version = 5;",
        )
        .unwrap();
    drop(connection);

    let connection = index.session().unwrap().connection;
    for table in ["meta", "version_dependency", "version_file"] {
        let count: i64 = connection
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0);
    }
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 7);
    let old_table: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name = 'project_equivalence'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(old_table, 0);
}

#[test]
fn version_dependencies_are_replaced_and_collected_with_their_version() {
    let (_root, index, _) = fixture();
    let index = index.session().unwrap();
    let hash = hash('a');
    let mut record = version("installed", 10, hash.clone());
    record.dependencies = vec![
        Dependency {
            project: Some(ProjectRef::new(PLATFORM, "required")),
            version: None,
            kind: DependencyKind::Required,
        },
        Dependency {
            project: None,
            version: Some(VersionRef::new(PLATFORM, "pinned")),
            kind: DependencyKind::Optional,
        },
        Dependency {
            project: Some(ProjectRef::new(PLATFORM, "embedded")),
            version: None,
            kind: DependencyKind::Embedded,
        },
    ];
    let lookup = Lookup {
        sha1: hash.clone(),
        platform: PLATFORM,
        version: Some(record.reference.clone()),
    };
    let expected = || {
        index
            .describe(std::slice::from_ref(&hash), None)
            .unwrap()
            .remove(0)
            .installed
            .unwrap()
            .dependencies
    };
    index
        .store(std::slice::from_ref(&record), &[], &[lookup], &[])
        .unwrap();
    assert_eq!(expected(), record.dependencies);

    record.dependencies.drain(..2);
    let orphan = VersionRecord {
        reference: VersionRef::new(PLATFORM, "orphan"),
        ..record.clone()
    };
    index.store(&[record, orphan], &[], &[], &[]).unwrap();
    assert_eq!(expected().len(), 1);
    index.collect().unwrap();
    let connection = &index.connection;
    let count: i64 = connection
        .query_row("SELECT count(*) FROM version_dependency", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn malformed_database_reopens_and_accepts_writes() {
    let (root, index, _) = fixture();
    let data = DataDir::isolated(root.path()).unwrap();
    let path = data.path(DataPath::ContentIndex);
    drop(index.session().unwrap());
    std::fs::write(path, b"not sqlite").unwrap();
    let index = index.session().unwrap();
    let sha1 = hash('c');
    index.store_fingerprints(&[(sha1.clone(), 42)]).unwrap();
    assert_eq!(index.fingerprint(&sha1).unwrap(), Some(42));
}

#[test]
fn concurrent_writers_wait_for_the_same_database() {
    let (_root, index, _) = fixture();
    let mut connection = index.session().unwrap().connection;
    let write = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let (started, receive) = std::sync::mpsc::channel();
    let other = index.clone();
    let writer = std::thread::spawn(move || {
        started.send(()).unwrap();
        other
            .session()
            .unwrap()
            .store_fingerprints(&[(hash('d'), 5)])
            .unwrap();
    });
    receive.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(!writer.is_finished());
    write.commit().unwrap();
    writer.join().unwrap();
    assert_eq!(
        index.session().unwrap().fingerprint(&hash('d')).unwrap(),
        Some(5)
    );
}
