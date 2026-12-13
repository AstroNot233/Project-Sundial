// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};
use std::sync::atomic::{AtomicI64, Ordering};

use crate::{Channel, Sha1, Target, clock::DAY};

use super::*;

#[path = "index/persistence.rs"]
mod persistence;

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
    let forge_project = ProjectRef::new(forge, 8);
    assert_eq!(described[2].identities, [forge_project, project]);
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
fn provider_matches_report_each_platform_in_input_order() {
    let (_root, index, _) = fixture();
    let session = index.session().unwrap();
    let (matched, _, project, _) = add_content(&session);
    let forge = Platform::CurseForge;
    let record = VersionRecord {
        reference: VersionRef::new(forge, 9),
        project: ProjectRef::new(forge, 8),
        ..version("fallback", 12, matched.clone())
    };
    let lookups = [
        Lookup {
            sha1: matched.clone(),
            platform: forge,
            version: Some(record.reference.clone()),
        },
        Lookup {
            sha1: hash('e'),
            platform: forge,
            version: None,
        },
    ];
    session.store(&[record], &[], &lookups, &[]).unwrap();
    let matches = session
        .provider_matches(&[hash('e'), matched, hash('d')])
        .unwrap();
    assert_eq!(matches[0], ProviderMatches::default());
    let both = &matches[1];
    assert_eq!(both.modrinth.as_ref().unwrap().project, project);
    assert_eq!(
        both.modrinth.as_ref().unwrap().version,
        VersionRef::new(PLATFORM, "installed")
    );
    let curseforge = both.curseforge.as_ref().unwrap();
    assert_eq!(curseforge.project, ProjectRef::new(forge, 8));
    assert_eq!(curseforge.version, VersionRef::new(forge, 9));
    assert_eq!(matches[2], ProviderMatches::default());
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
    assert!(stale.project_stale && stale.update_stale);
    assert_eq!(stale.project, entries[0].project);
    assert_eq!(stale.latest, entries[0].latest);
    assert_eq!(stale.update, entries[0].update);
}

#[test]
fn expired_lookup_misses_remain_visible_until_replaced() {
    let (_root, index, clock) = fixture();
    let index = index.session().unwrap();
    let hash = hash('d');
    let misses = [PLATFORM, Platform::CurseForge].map(|platform| Lookup {
        sha1: hash.clone(),
        platform,
        version: None,
    });
    index.store(&[], &[], &misses, &[]).unwrap();
    let hashes = std::slice::from_ref(&hash);
    let fresh = &index.describe(hashes, None).unwrap()[0];
    assert!(fresh.unmatched);
    assert!(!fresh.needs_refresh(true, false));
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
        .query_row("SELECT MIN(expires_at) FROM file_lookup", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert!((NOW + 2 * DAY * 9 / 10..=NOW + 2 * DAY).contains(&expires));
    clock.0.store(NOW + 2 * DAY, Ordering::Relaxed);
    for platform in [PLATFORM, Platform::CurseForge] {
        assert_eq!(
            index
                .lookup_needs(hashes, platform, Freshen::Expired)
                .unwrap(),
            hashes
        );
    }
    let stale = &index.describe(hashes, None).unwrap()[0];
    assert!(stale.unmatched);
    assert!(stale.needs_refresh(true, false));

    let version = version("recognized", 10, hash.clone());
    let matched = Lookup {
        sha1: hash.clone(),
        platform: PLATFORM,
        version: Some(version.reference.clone()),
    };
    index
        .store(std::slice::from_ref(&version), &[], &[matched], &[])
        .unwrap();
    let current = index.describe(hashes, None).unwrap().remove(0);
    assert!(!current.unmatched);
    assert_eq!(current.installed, Some(version));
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
    let empty = Description {
        modrinth_lookup_needed: true,
        curseforge_lookup_needed: true,
        ..Description::default()
    };
    assert_eq!(
        index.describe(&[old, new], None).unwrap(),
        [empty.clone(), empty]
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
