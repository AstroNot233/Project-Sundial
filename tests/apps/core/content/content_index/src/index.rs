// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::atomic::{AtomicI64, Ordering};

use crate::{Channel, Platform, ProjectRef, Sha1, Target, VersionRef, clock::DAY};

use super::*;

const NOW: i64 = 1_800_000_000;
const PLATFORM: Platform = Platform::Modrinth;

struct ManualClock(AtomicI64);

impl Clock for ManualClock {
    fn now(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }
}

fn fixture() -> (tempfile::TempDir, ContentIndex, Arc<ManualClock>) {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let clock = Arc::new(ManualClock(AtomicI64::new(NOW)));
    let index = ContentIndex::with_clock(&data, clock.clone(), fastrand::Rng::with_seed(42));
    (root, index, clock)
}

fn hash(digit: char) -> Sha1 {
    digit.to_string().repeat(40).parse().unwrap()
}

fn version(id: &str, published_at: i64, sha1: Sha1) -> VersionRecord {
    VersionRecord {
        reference: VersionRef::new(PLATFORM, id),
        project: ProjectRef::new(PLATFORM, "test"),
        label: id.to_owned(),
        channel: Channel::Beta,
        published_at,
        primary_sha1: Some(sha1),
        file_name: Some("example.jar".into()),
        loaders: vec!["fabric".into()],
        game_versions: vec!["1.21.11".into()],
        dependencies: Vec::new(),
    }
}

fn add_content(index: &ContentIndex) -> (Sha1, Sha1, ProjectRef, Target) {
    let old = hash('a');
    let new = hash('b');
    let installed = version("installed", 10, old.clone());
    let latest = version("latest", 11, new.clone());
    let project = ProjectRecord {
        reference: installed.project.clone(),
        slug: "test-mod".into(),
        name: "Test mod".into(),
        authors: vec!["Author".into()],
        icon_url: None,
        latest: Some(latest.reference.clone()),
    };
    let target = Target::new(vec!["fabric".into()], "1.21.11".into(), Channel::Release);
    let update = UpdateRecord {
        project: project.reference.clone(),
        target: target.for_installed(Channel::Beta),
        latest: Some(latest.reference.clone()),
    };
    let lookups = [
        Lookup {
            sha1: old.clone(),
            platform: PLATFORM,
            version: Some(installed.reference.clone()),
        },
        Lookup {
            sha1: new.clone(),
            platform: PLATFORM,
            version: Some(latest.reference.clone()),
        },
    ];
    let reference = project.reference.clone();
    index
        .store(&[installed, latest], &[project], &lookups, &[update])
        .unwrap();
    (old, new, reference, target)
}

#[test]
fn cache_creates_wal_schema_and_recreates_unknown_versions() {
    let (_root, index, _) = fixture();
    let connection = index.connection().unwrap();
    let mode: String = connection
        .pragma_query_value(None, "journal_mode", |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    connection.execute_batch("CREATE TABLE extra(x); CREATE VIEW extra_view AS SELECT * FROM extra; PRAGMA user_version = 12;").unwrap();
    drop(connection);
    let connection = index.connection().unwrap();
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 2);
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
fn version_one_is_recreated_without_old_rows() {
    let (_root, index, _) = fixture();
    let connection = index.connection().unwrap();
    connection.execute_batch("DROP TABLE version_dependency; INSERT INTO meta VALUES ('old', 1); PRAGMA user_version = 1;").unwrap();
    drop(connection);

    let connection = index.connection().unwrap();
    for table in ["meta", "version_dependency"] {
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
    assert_eq!(version, 2);
}

#[test]
fn version_dependencies_are_replaced_and_collected_with_their_version() {
    let (_root, index, _) = fixture();
    let hash = hash('a');
    let mut record = version("installed", 10, hash.clone());
    record.dependencies = vec![
        Dependency {
            project: Some(ProjectRef::new(PLATFORM, "required")),
            kind: DependencyKind::Required,
        },
        Dependency {
            project: None,
            kind: DependencyKind::Optional,
        },
        Dependency {
            project: Some(ProjectRef::new(PLATFORM, "embedded")),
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
    let connection = index.connection().unwrap();
    let count: i64 = connection
        .query_row("SELECT count(*) FROM version_dependency", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn malformed_database_reopens_and_accepts_writes() {
    let (_root, index, _) = fixture();
    std::fs::create_dir_all(index.path.parent().unwrap()).unwrap();
    std::fs::write(&index.path, b"not sqlite").unwrap();
    let sha1 = hash('c');
    index.store_fingerprint(&sha1, 42).unwrap();
    assert_eq!(index.fingerprint(&sha1).unwrap(), Some(42));
}

#[test]
fn concurrent_writers_wait_for_the_same_database() {
    let (_root, index, _) = fixture();
    let mut connection = index.connection().unwrap();
    let write = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let (started, receive) = std::sync::mpsc::channel();
    let other = index.clone();
    let writer = std::thread::spawn(move || {
        started.send(()).unwrap();
        other.store_fingerprint(&hash('d'), 5).unwrap();
    });
    receive.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(!writer.is_finished());
    write.commit().unwrap();
    writer.join().unwrap();
    assert_eq!(index.fingerprint(&hash('d')).unwrap(), Some(5));
}

#[test]
fn candidate_is_computed_from_the_installed_hash_and_channel() {
    let (_root, index, clock) = fixture();
    let (old, new, project, target) = add_content(&index);
    let entries = index.describe(&[old.clone(), new], Some(&target)).unwrap();
    assert!(entries[0].update_checked);
    assert!(entries[0].update.is_some());
    assert!(entries[1].update_checked);
    assert!(entries[1].update.is_none());
    assert!(!entries[0].project_stale);
    assert!(!index.project_needs(&project, Freshen::Expired).unwrap());
    assert!(index.project_needs(&project, Freshen::All).unwrap());
    clock.0.store(NOW + 7 * DAY, Ordering::Relaxed);
    let stale = &index.describe(&[old], Some(&target)).unwrap()[0];
    assert!(stale.project_stale && stale.update_stale && stale.update.is_some());
}

#[test]
fn negative_lookups_expire_with_seeded_jitter() {
    let (_root, index, clock) = fixture();
    let hash = hash('d');
    index
        .store(
            &[],
            &[],
            &[Lookup {
                sha1: hash.clone(),
                platform: PLATFORM,
                version: None,
            }],
            &[],
        )
        .unwrap();
    let hashes = std::slice::from_ref(&hash);
    assert!(
        index
            .lookup_needs(hashes, PLATFORM, Freshen::Expired)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        index.lookup_needs(hashes, PLATFORM, Freshen::All).unwrap(),
        hashes
    );
    let expires: i64 = index
        .connection()
        .unwrap()
        .query_row("SELECT expires_at FROM file_lookup", [], |row| row.get(0))
        .unwrap();
    assert!((NOW + 2 * DAY * 9 / 10..=NOW + 2 * DAY).contains(&expires));
    clock.0.store(expires, Ordering::Relaxed);
    assert_eq!(
        index
            .lookup_needs(hashes, PLATFORM, Freshen::Expired)
            .unwrap(),
        hashes
    );
}

#[test]
fn an_incomplete_transaction_preserves_the_stored_project() {
    let (_root, index, _) = fixture();
    let (old, _, _, _) = add_content(&index);
    let mut project = index
        .describe(std::slice::from_ref(&old), None)
        .unwrap()
        .remove(0)
        .project
        .unwrap();
    let before = project.clone();
    project.latest = Some(VersionRef::new(PLATFORM, "missing"));
    assert!(matches!(
        index.store(&[], &[project], &[], &[]),
        Err(IndexError::Incomplete)
    ));
    assert_eq!(
        index.describe(&[old], None).unwrap()[0].project.as_ref(),
        Some(&before)
    );
}

#[test]
fn daily_collection_prunes_unreachable_rows() {
    let (_root, index, clock) = fixture();
    let (old, new, project, _) = add_content(&index);
    index
        .connection()
        .unwrap()
        .execute(
            "INSERT INTO project_icon VALUES (?1, 'https://example.invalid/icon', 'png', ?2)",
            rusqlite::params![project.as_str(), NOW],
        )
        .unwrap();
    assert!(index.collect().unwrap());
    assert!(!index.collect().unwrap());
    clock.0.store(NOW + 90 * DAY, Ordering::Relaxed);
    assert!(index.collect().unwrap());
    let connection = index.connection().unwrap();
    for table in [
        "file",
        "file_lookup",
        "version",
        "project",
        "update_check",
        "project_icon",
    ] {
        let count: i64 = connection
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0, "{table}");
    }
    assert_eq!(
        index.describe(&[old, new], None).unwrap(),
        [Description::default(), Description::default()]
    );
}

#[test]
fn candidates_with_the_same_bytes_or_an_older_date_are_up_to_date() {
    let (_root, index, _) = fixture();
    let (old, new, project, target) = add_content(&index);
    let same_bytes = version("same-bytes", 12, old.clone());
    let older = version("older", 9, new);
    let target_with_beta = target.for_installed(Channel::Beta);
    let hashes = std::slice::from_ref(&old);
    for candidate in [same_bytes, older] {
        let update = UpdateRecord {
            project: project.clone(),
            target: target_with_beta.clone(),
            latest: Some(candidate.reference.clone()),
        };
        index.store(&[candidate], &[], &[], &[update]).unwrap();
        let result = &index.describe(hashes, Some(&target)).unwrap()[0];
        assert!(result.update_checked);
        assert!(result.update.is_none());
    }
    assert!(
        !index
            .update_needs(&project, &target_with_beta, Freshen::Expired)
            .unwrap()
    );
    assert!(
        index
            .update_needs(&project, &target_with_beta, Freshen::All)
            .unwrap()
    );
}
