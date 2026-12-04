// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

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

fn add_content(index: &IndexSession<'_>) -> (Sha1, Sha1, ProjectRef, Target) {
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
        key: UpdateKey::new(
            project.reference.clone(),
            target.for_installed(Channel::Beta),
            &old,
        ),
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
fn installed_matches_keep_input_order_and_share_provider_precedence_with_listing() {
    let (_root, index, _) = fixture();
    let session = index.session().unwrap();
    let (matched, _, project, _) = add_content(&session);
    let forge = Platform::CurseForge;
    let other = hash('c');
    let record = VersionRecord {
        reference: VersionRef::new(forge, 9),
        project: ProjectRef::new(forge, 8),
        ..version("fallback", 12, other.clone())
    };
    let lookups = [matched.clone(), other.clone()].map(|sha1| Lookup {
        sha1,
        platform: forge,
        version: Some(record.reference.clone()),
    });
    session.store(&[record], &[], &lookups, &[]).unwrap();
    let inputs = [other, hash('d'), matched];
    let matches = session.installed_matches(&inputs).unwrap();
    assert_eq!(matches[0].as_ref().unwrap().platform, forge);
    assert!(matches[1].is_none());
    assert_eq!(matches[2].as_ref().unwrap().project, project);
    let described = session.describe(&inputs, None).unwrap();
    assert_eq!(
        matches
            .iter()
            .map(|entry| entry.as_ref().map(|entry| entry.platform))
            .collect::<Vec<_>>(),
        described
            .iter()
            .map(|entry| entry.platform)
            .collect::<Vec<_>>()
    );
}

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
    assert_eq!(version, 3);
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
    let (root, index, _) = fixture();
    let data = DataDir::isolated(root.path()).unwrap();
    let path = data.path(DataPath::ContentIndex);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let connection = Connection::open(path).unwrap();
    connection.execute_batch("CREATE TABLE meta(key TEXT, value INTEGER); INSERT INTO meta VALUES ('old', 1); PRAGMA user_version = 1;").unwrap();
    drop(connection);

    let connection = index.session().unwrap().connection;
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
    assert_eq!(version, 3);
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

#[test]
fn candidate_is_computed_from_the_installed_hash_and_channel() {
    let (_root, index, clock) = fixture();
    let index = index.session().unwrap();
    let (old, new, project, target) = add_content(&index);
    let entries = index
        .describe(&[old.clone(), new.clone()], Some(&target))
        .unwrap();
    assert!(entries[0].update_checked);
    assert!(entries[0].update.is_some());
    assert!(!entries[1].update_checked);
    assert!(entries[1].update.is_none());
    let key = UpdateKey::new(project.clone(), target.for_installed(Channel::Beta), &new);
    index
        .store(&[], &[], &[], &[UpdateRecord { key, latest: None }])
        .unwrap();
    let both = index.describe(&[old.clone(), new], Some(&target)).unwrap();
    assert!(both[0].update.is_some());
    assert!(both[1].update_checked);
    assert!(both[1].update.is_none());
    assert!(!entries[0].project_stale);
    let keys = [project, ProjectRef::new(PLATFORM, "missing")];
    assert_eq!(
        index.stale_projects(&keys, Freshen::Expired).unwrap(),
        [keys[1].clone()].into()
    );
    assert_eq!(
        index.stale_projects(&keys, Freshen::All).unwrap(),
        keys.into()
    );
    clock.0.store(NOW + 7 * DAY, Ordering::Relaxed);
    let stale = &index.describe(&[old], Some(&target)).unwrap()[0];
    assert!(stale.project_stale && stale.update_stale && stale.update.is_some());
}

#[test]
fn negative_lookups_expire_with_seeded_jitter() {
    let (_root, index, clock) = fixture();
    let index = index.session().unwrap();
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
        .connection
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
    let index = index.session().unwrap();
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
    let index = index.session().unwrap();
    let (old, new, project, _) = add_content(&index);
    index
        .connection
        .execute(
            "INSERT INTO project_icon VALUES (?1, 'https://example.invalid/icon', 'png', ?2)",
            rusqlite::params![project.as_str(), NOW],
        )
        .unwrap();
    assert!(index.collect().unwrap());
    assert!(!index.collect().unwrap());
    clock.0.store(NOW + 90 * DAY, Ordering::Relaxed);
    assert!(index.collect().unwrap());
    let connection = &index.connection;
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
    let index = index.session().unwrap();
    let (old, new, project, target) = add_content(&index);
    let same_bytes = version("same-bytes", 12, old.clone());
    let older = version("older", 9, new);
    let target_with_beta = target.for_installed(Channel::Beta);
    let hashes = std::slice::from_ref(&old);
    for candidate in [same_bytes, older] {
        let update = UpdateRecord {
            key: UpdateKey::new(project.clone(), target_with_beta.clone(), &old),
            latest: Some(candidate.reference.clone()),
        };
        index.store(&[candidate], &[], &[], &[update]).unwrap();
        let result = &index.describe(hashes, Some(&target)).unwrap()[0];
        assert!(result.update_checked);
        assert!(result.update.is_none());
    }
    let keys = [UpdateKey::new(project, target_with_beta, &old)];
    assert!(
        index
            .stale_updates(&keys, Freshen::Expired)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        index.stale_updates(&keys, Freshen::All).unwrap(),
        keys.into()
    );
}

#[test]
fn a_session_reuses_connection_local_state_for_queries_and_writes() {
    let (_root, index, _) = fixture();
    let session = index.session().unwrap();
    session
        .connection
        .execute_batch(
            "CREATE TEMP TABLE audit(sha1 TEXT);
         CREATE TEMP TRIGGER audit_insert AFTER INSERT ON main.file
         BEGIN INSERT INTO audit VALUES (NEW.sha1); END;",
        )
        .unwrap();
    for (fingerprint, digit) in ('a'..='f').enumerate() {
        let sha1 = hash(digit);
        session
            .store_fingerprints(&[(sha1.clone(), fingerprint as u32)])
            .unwrap();
        assert_eq!(
            session.fingerprint(&sha1).unwrap(),
            Some(fingerprint as u32)
        );
    }
    let count: i64 = session
        .connection
        .query_row("SELECT count(*) FROM audit", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 6);
}

#[test]
fn independent_sessions_read_concurrently() {
    let (_root, index, _) = fixture();
    let (old, _, _, target) = add_content(&index.session().unwrap());
    let barrier = std::sync::Barrier::new(2);
    let read = || {
        let session = index.session().unwrap();
        barrier.wait();
        for _ in 0..32 {
            let rows = session
                .describe(std::slice::from_ref(&old), Some(&target))
                .unwrap();
            assert_eq!(rows[0].platform, Some(PLATFORM));
        }
    };
    std::thread::scope(|scope| {
        scope.spawn(read);
        read();
    });
}
