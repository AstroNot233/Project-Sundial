// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::atomic::{AtomicUsize, Ordering};

use axlauncher_content_index::{FileStamp, unix_nanos};
use axlauncher_domain::ResourceKind;
use axlauncher_storage::DataDir;

use super::*;
use crate::ports::FingerprintMatches;
use axlauncher_spi::curseforge::{FileFilters, Mod, ModLoaderType, Page, PageRequest};

const HASH: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
const FINGERPRINT: u32 = 1_621_425_345;
const OTHER_HASH: &str = "a000000000000000000000000000000000000000";

#[derive(Default)]
pub(crate) struct Fake {
    failure: Option<CatalogError>,
    calls: AtomicUsize,
    matches_pack: bool,
    project: Option<&'static str>,
}

impl CurseForgeCatalog for Fake {
    async fn project_files(
        &self,
        _: u32,
        _: &FileFilters,
        _: PageRequest,
    ) -> Result<Page<File>, CatalogError> {
        unreachable!("no project file listing requested")
    }

    fn configured(&self) -> bool {
        true
    }

    async fn fingerprints(&self, fingerprints: &[u32]) -> Result<FingerprintMatches, CatalogError> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        if let Some(error) = self.failure {
            return Err(error);
        }
        if self.matches_pack && fingerprints.contains(&FINGERPRINT) {
            let pack = file(Some(HASH), 1, 3, "2026-01-01T00:00:00Z");
            return Ok(BTreeMap::from([(FINGERPRINT, vec![pack])]));
        }
        Ok(BTreeMap::new())
    }

    async fn projects(&self, ids: &[u32]) -> Result<Vec<Mod>, CatalogError> {
        Ok(self
            .project
            .filter(|_| ids.contains(&5))
            .into_iter()
            .map(|project| serde_json::from_str(project).unwrap())
            .collect())
    }
    async fn files(&self, _: &[u32]) -> Result<Vec<File>, CatalogError> {
        Ok(Vec::new())
    }
}

fn setup() -> (
    tempfile::TempDir,
    ContentIndex,
    std::path::PathBuf,
    FileStamp,
) {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let path = root.path().join("mod.jar");
    std::fs::write(&path, b"abc").unwrap();
    let stamp = FileStamp {
        size: 3,
        mtime_ns: unix_nanos(path.metadata().unwrap().modified().unwrap()).unwrap(),
    };
    (root, ContentIndex::new(&data), path, stamp)
}

#[tokio::test]
async fn fingerprinting_reuses_the_stored_value_after_an_independent_lookup() {
    let (_root, index, path, stamp) = setup();
    let fake = Fake::default();
    let sha1 = HASH.parse::<Sha1>().unwrap();
    let local = || {
        LocalHash::new(
            sha1.clone(),
            ResourceKind::Mod,
            path.clone(),
            Some(stamp),
            None,
        )
    };
    let stop = CancellationToken::new();
    let mut fallback = Fallback::new(Some(&fake));
    fallback
        .resolve(&index, vec![local()], None, Freshen::Expired, &stop)
        .await
        .unwrap();
    assert_eq!(fake.calls.load(Ordering::Relaxed), 1);
    miss(&index, &sha1);
    assert_eq!(
        index.session().unwrap().fingerprint(&sha1).unwrap(),
        Some(FINGERPRINT)
    );
    std::fs::remove_file(&path).unwrap();
    fallback
        .resolve(&index, vec![local()], None, Freshen::All, &stop)
        .await
        .unwrap();
    assert_eq!(fake.calls.load(Ordering::Relaxed), 2);
    let entry = index
        .session()
        .unwrap()
        .describe(&[sha1], None)
        .unwrap()
        .remove(0);
    assert!(entry.unmatched);
}

#[tokio::test]
async fn curseforge_only_packs_get_project_metadata_without_mod_updates() {
    let (_root, index, path, stamp) = setup();
    let sha1: Sha1 = HASH.parse().unwrap();
    miss(&index, &sha1);
    let fake = Fake {
        matches_pack: true,
        project: Some(
            r#"{
            "id": 5, "gameId": 432, "name": "Example data pack", "slug": "example", "summary": "Example", "links": {},
            "latestFilesIndexes": [{"gameVersion": "1.20.1", "fileId": 2, "releaseType": 1, "modLoader": 1}]
        }"#,
        ),
        ..Fake::default()
    };
    let mut fallback = Fallback::new(Some(&fake));
    let local = LocalHash::new(
        sha1.clone(),
        ResourceKind::DataPack,
        path,
        Some(stamp),
        None,
    );
    let target = Target::new(vec!["forge".into()], "1.20.1".into(), Channel::Release);
    fallback
        .resolve(
            &index,
            vec![local],
            Some(&target),
            Freshen::Expired,
            &CancellationToken::new(),
        )
        .await
        .unwrap();

    let mut entries = [crate::ContentEntry::local(
        "datapacks/example.zip",
        ResourceKind::DataPack,
        3,
        Some(sha1),
        true,
        crate::UpdateState::Unchecked,
    )];
    crate::ContentEntry::read_metadata(&mut entries, &index, Some(&target), true);
    assert_eq!(
        entries[0].catalog_details().project_name,
        Some("Example data pack")
    );
    assert_eq!(
        entries[0].state,
        crate::ContentState::Identified(Platform::CurseForge)
    );
    let updates = index
        .session()
        .unwrap()
        .project_updates(&ProjectRef::new(PLATFORM, 5))
        .unwrap();
    assert!(updates.is_empty());
}

#[tokio::test]
async fn errors_skip_the_round_but_preserve_fingerprints_for_the_next_lookup() {
    for failure in [
        CatalogError::MissingApiKey,
        CatalogError::InvalidApiKey,
        CatalogError::FingerprintIndexUnavailable,
        CatalogError::RateLimited {
            retry_after_seconds: 5,
        },
        CatalogError::AccessDenied { status: 403 },
    ] {
        let (_root, index, path, stamp) = setup();
        let sha1 = HASH.parse::<Sha1>().unwrap();
        miss(&index, &sha1);
        assert_skipped(&index, &path, stamp, &sha1, failure).await;
    }
}

#[tokio::test]
async fn a_missing_project_does_not_lose_the_file_match_or_skip_the_next_batch() {
    let (_root, index, path, stamp) = setup();
    let sha1: Sha1 = HASH.parse().unwrap();
    let catalog = Fake {
        matches_pack: true,
        ..Fake::default()
    };
    let mut fallback = Fallback::new(Some(&catalog));
    let stop = CancellationToken::new();
    let local = LocalHash::new(sha1.clone(), ResourceKind::Mod, path, Some(stamp), None);
    fallback
        .resolve(&index, vec![local], None, Freshen::Expired, &stop)
        .await
        .unwrap();
    let session = index.session().unwrap();
    let record = session.provider_matches(&[sha1]).unwrap().remove(0);
    let found = record.curseforge.unwrap();
    assert_eq!(found.project.id(), "5");
    assert_eq!(found.version.id(), "1");

    let another: Sha1 = OTHER_HASH.parse().unwrap();
    session
        .store_fingerprints(&[(another.clone(), FINGERPRINT + 1)])
        .unwrap();
    fallback
        .resolve(
            &index,
            vec![LocalHash::synthetic(another.clone())],
            None,
            Freshen::Expired,
            &stop,
        )
        .await
        .unwrap();
    assert_eq!(catalog.calls.load(Ordering::Relaxed), 2);
    assert_eq!(fallback.coverage(), RemoteCoverage::CurseForgeSkipped);
    assert!(
        session
            .lookup_needs(&[another], PLATFORM, Freshen::Expired)
            .unwrap()
            .is_empty()
    );
}

async fn assert_skipped(
    index: &ContentIndex,
    path: &std::path::Path,
    stamp: FileStamp,
    sha1: &Sha1,
    failure: CatalogError,
) {
    let fake = Fake {
        failure: Some(failure),
        ..Fake::default()
    };
    let local = || {
        LocalHash::new(
            sha1.clone(),
            ResourceKind::Mod,
            path.to_owned(),
            Some(stamp),
            None,
        )
    };
    let stop = CancellationToken::new();
    let mut fallback = Fallback::new(Some(&fake));
    for _ in 0..2 {
        fallback
            .resolve(index, vec![local()], None, Freshen::Expired, &stop)
            .await
            .unwrap();
    }
    assert!(matches!(
        fallback.coverage(),
        RemoteCoverage::CurseForgeSkipped | RemoteCoverage::RateLimited { .. }
    ));
    assert_eq!(
        index.session().unwrap().fingerprint(sha1).unwrap(),
        Some(FINGERPRINT)
    );
    assert_eq!(
        index
            .session()
            .unwrap()
            .lookup_needs(std::slice::from_ref(sha1), PLATFORM, Freshen::Expired)
            .unwrap(),
        std::slice::from_ref(sha1)
    );
    assert_eq!(fake.calls.load(Ordering::Relaxed), 1);

    std::fs::remove_file(path).unwrap();
    let recovered = Fake::default();
    Fallback::new(Some(&recovered))
        .resolve(index, vec![local()], None, Freshen::Expired, &stop)
        .await
        .unwrap();
    assert_eq!(recovered.calls.load(Ordering::Relaxed), 1);
}

fn miss(index: &ContentIndex, sha1: &Sha1) {
    index
        .session()
        .unwrap()
        .store(
            &[],
            &[],
            &[Lookup {
                sha1: sha1.clone(),
                platform: Platform::Modrinth,
                version: None,
            }],
            &[],
        )
        .unwrap();
}

fn file(hash: Option<&str>, id: u32, length: u64, date: &str) -> File {
    serde_json::from_value(serde_json::json!({
        "id": id, "modId": 5, "gameId": 432, "displayName": "Demo", "fileName": "demo.jar",
        "fileLength": length, "isAvailable": true, "gameVersions": ["1.20.1"], "fileDate": date,
        "releaseType": 1, "hashes": hash.map(|value| vec![serde_json::json!({"algo": 1, "value": value})]).unwrap_or_default()
    })).unwrap()
}

#[test]
fn fingerprints_reject_sha1_collisions_and_ambiguous_length_matches() {
    let (_root, _, path, stamp) = setup();
    let local = LocalHash::new(
        HASH.parse().unwrap(),
        ResourceKind::Mod,
        path,
        Some(stamp),
        None,
    );
    let date = "2026-01-01T00:00:00Z";
    let wrong = file(Some(OTHER_HASH), 1, 3, date);
    assert!(match_file(&[wrong], &local).is_none());
    assert_eq!(match_file(&[file(None, 2, 3, date)], &local).unwrap().id, 2);
    assert!(match_file(&[file(None, 2, 3, date), file(None, 3, 3, date)], &local).is_none());
    let preferred = [file(None, 2, 3, date), file(Some(HASH), 3, 3, date)];
    assert_eq!(match_file(&preferred, &local).unwrap().id, 3);
}

#[test]
fn compatible_indexes_match_the_exact_game_loader_and_channel() {
    let project: Mod = serde_json::from_str(
        r#"{
        "id": 5, "gameId": 432, "name": "Demo", "slug": "demo", "summary": "Demo", "links": {},
        "latestFilesIndexes": [
            {"gameVersion": "1.20.1", "fileId": 1, "releaseType": 1, "modLoader": 1},
            {"gameVersion": "1.20.1", "fileId": 2, "releaseType": 2, "modLoader": 6},
            {"gameVersion": "1.20.1", "fileId": 3, "releaseType": 3, "modLoader": 1},
            {"gameVersion": "1.20.1", "fileId": 4, "releaseType": 1},
            {"gameVersion": "1.20.1", "fileId": 5, "releaseType": 1, "modLoader": 4},
            {"gameVersion": "1.21.11", "fileId": 6, "releaseType": 1, "modLoader": 6}
        ]
    }"#,
    )
    .unwrap();
    let target = Target::new(
        vec!["neoforge".into(), "forge".into()],
        "1.20.1".into(),
        Channel::Beta,
    );
    assert_eq!(
        project::compatible_ids(
            &project,
            &target,
            &[ModLoaderType::NeoForge, ModLoaderType::Forge]
        ),
        [1, 2]
    );
    let older = file(Some(HASH), 1, 3, "2026-01-01T00:00:00Z");
    let later = file(Some(OTHER_HASH), 2, 3, "2026-01-02T00:00:00Z");
    assert_eq!(
        newest([&later, &older].into_iter())
            .unwrap()
            .unwrap()
            .reference
            .id(),
        "2"
    );
}
