// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[tokio::test]
async fn compatible_updates_use_primary_files_and_cache_absence() {
    let (_root, index) = index();
    let hashes = [hash(2)];
    let target = Target::new(
        vec!["quilt".into(), "fabric".into()],
        "1.21.11".into(),
        Channel::Release,
    );
    let catalog = Fake {
        matched: hashes.to_vec(),
        ..Fake::default()
    };
    for _ in 0..2 {
        assert_eq!(
            run_target(&index, &catalog, &hashes, Freshen::Expired, Some(&target)).await,
            RemoteCoverage::Modrinth
        );
    }
    {
        let requests = catalog.compatible_requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].loaders.as_deref().unwrap(), ["quilt", "fabric"]);
    }
    let updated = index
        .session()
        .unwrap()
        .describe(&hashes, Some(&target))
        .unwrap()
        .remove(0);
    let update = updated.update.unwrap();
    assert_eq!(update.label, "primary");
    assert_eq!(update.file_name.as_deref(), Some("test.jar"));
    assert_eq!(update.primary_sha1, Some(WRONG_HASH.parse().unwrap()));
    let catalog = Fake {
        omit_compatible: true,
        ..Fake::default()
    };
    assert_eq!(
        run_target(&index, &catalog, &hashes, Freshen::All, Some(&target)).await,
        RemoteCoverage::Modrinth
    );
    let checked = index
        .session()
        .unwrap()
        .describe(&hashes, Some(&target))
        .unwrap()
        .remove(0);
    assert!(checked.update_checked);
    assert!(checked.update.is_none());
}

#[tokio::test]
async fn progressive_batches_cache_definite_omissions() {
    let (_root, index) = index();
    let catalog = Fake::default();
    let hashes: Vec<_> = (0..130).map(hash).collect();
    assert_eq!(
        run(&index, &catalog, &hashes, Freshen::Expired).await,
        RemoteCoverage::Modrinth
    );
    let requested = catalog.requested.lock().unwrap();
    assert_eq!(
        requested.iter().map(Vec::len).collect::<Vec<_>>(),
        [16, 100, 14]
    );
    assert_eq!(
        requested.iter().flatten().cloned().collect::<Vec<_>>(),
        hashes.iter().map(ToString::to_string).collect::<Vec<_>>()
    );
    assert!(
        index
            .session()
            .unwrap()
            .lookup_needs(&hashes, MODRINTH, Freshen::Expired)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        index
            .session()
            .unwrap()
            .lookup_needs(&hashes, Platform::CurseForge, Freshen::Expired)
            .unwrap(),
        hashes
    );
}

#[tokio::test]
async fn provider_errors_and_incorrect_matches_leave_lookups_unresolved() {
    let (_root, index) = index();
    let hashes = [hash(1), hash(2)];
    for error in [
        CatalogError::Timeout,
        CatalogError::Transport,
        CatalogError::InvalidRequest,
        CatalogError::InvalidResponse,
        CatalogError::NotFound,
        CatalogError::AccessDenied { status: 403 },
        CatalogError::Http { status: 500 },
    ] {
        let catalog = Fake {
            lookup_error: Mutex::new(Some((1, error))),
            ..Fake::default()
        };
        assert_eq!(
            run(&index, &catalog, &hashes, Freshen::Expired).await,
            RemoteCoverage::Offline
        );
        assert_eq!(
            index
                .session()
                .unwrap()
                .lookup_needs(&hashes, MODRINTH, Freshen::Expired)
                .unwrap(),
            hashes
        );
    }
    let limited = Fake {
        lookup_error: Mutex::new(Some((
            1,
            CatalogError::RateLimited {
                retry_after_seconds: 7,
            },
        ))),
        ..Fake::default()
    };
    assert_eq!(
        run(&index, &limited, &hashes, Freshen::Expired).await,
        RemoteCoverage::RateLimited {
            retry_after_seconds: 7
        }
    );
    let wrong = Fake {
        matched: vec![hashes[1].clone()],
        wrong_hash: true,
        ..Fake::default()
    };
    assert_eq!(
        run(&index, &wrong, &hashes, Freshen::Expired).await,
        RemoteCoverage::Offline
    );
    assert_eq!(
        index
            .session()
            .unwrap()
            .lookup_needs(&hashes, MODRINTH, Freshen::Expired)
            .unwrap(),
        hashes
    );
}

#[tokio::test]
async fn a_second_batch_author_lookup_failure_preserves_all_export_references() {
    let (_root, index) = index();
    let hashes: Vec<_> = (0..52).map(hash).collect();
    let catalog = Fake {
        matched: hashes.clone(),
        failing_team_check: Some(2),
        ..Fake::default()
    };
    assert_eq!(
        run(&index, &catalog, &hashes, Freshen::All).await,
        RemoteCoverage::Offline
    );
    let session = index.session().unwrap();
    let expected_sha512 = "ab".repeat(64);
    let entries = session.provider_matches(&hashes).unwrap();
    assert_eq!(entries.len(), hashes.len());
    for (hash, entry) in hashes.iter().zip(entries) {
        let file = entry.modrinth.unwrap().file.unwrap();
        assert_eq!(&file.sha1, hash);
        assert_eq!(file.url.as_deref(), Some(FILE_URL));
        assert_eq!(file.sha512.as_deref(), Some(expected_sha512.as_str()));
    }
    assert!(
        session
            .lookup_needs(&hashes, MODRINTH, Freshen::Expired)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn only_the_failed_batch_needs_another_lookup_after_the_stream_finishes() {
    let (_root, index) = index();
    let hashes: Vec<_> = (0..130).map(hash).collect();
    let catalog = Fake {
        matched: hashes.last().cloned().into_iter().collect(),
        lookup_error: Mutex::new(Some((2, CatalogError::Transport))),
        ..Fake::default()
    };
    assert_eq!(
        run(&index, &catalog, &hashes, Freshen::Expired).await,
        RemoteCoverage::Offline
    );
    let session = index.session().unwrap();
    assert_eq!(
        session
            .lookup_needs(&hashes, MODRINTH, Freshen::Expired)
            .unwrap(),
        hashes[16..116],
    );
    let last = std::slice::from_ref(hashes.last().unwrap());
    assert!(
        session.provider_matches(last).unwrap()[0]
            .modrinth
            .is_some()
    );

    assert_eq!(
        run(&index, &catalog, &hashes, Freshen::Expired).await,
        RemoteCoverage::Modrinth
    );
    let requested = catalog.requested.lock().unwrap();
    assert_eq!(
        requested.iter().map(Vec::len).collect::<Vec<_>>(),
        [16, 100, 14, 100]
    );
    assert!(
        session
            .lookup_needs(&hashes, MODRINTH, Freshen::Expired)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_modrinth_lookup_failure_does_not_skip_the_curseforge_batch() {
    let (_root, index) = index();
    let sha1 = hash(7);
    let session = index.session().unwrap();
    session.store_fingerprints(&[(sha1.clone(), 7)]).unwrap();
    let catalog = Fake {
        lookup_error: Mutex::new(Some((1, CatalogError::Transport))),
        ..Fake::default()
    };
    let forge = crate::curseforge::TestCurseForge::default();
    assert_eq!(
        run_hashes(
            &index,
            &catalog,
            [LocalHash::synthetic(sha1.clone())],
            Freshen::Expired,
            None,
            Some(&forge)
        )
        .await,
        RemoteCoverage::Offline
    );
    assert!(
        session
            .lookup_needs(&[sha1], Platform::CurseForge, Freshen::Expired)
            .unwrap()
            .is_empty()
    );
}
