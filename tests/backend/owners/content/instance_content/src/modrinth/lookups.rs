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
        matched: Some(hashes[0].clone()),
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
        CatalogError::WorkerUnavailable,
        CatalogError::WorkerProtocol,
        CatalogError::InvalidRequest,
        CatalogError::InvalidResponse,
        CatalogError::NotFound,
        CatalogError::AccessDenied { status: 403 },
        CatalogError::Http { status: 500 },
    ] {
        let catalog = Fake {
            lookup_error: Mutex::new(Some(error)),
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
        lookup_error: Mutex::new(Some(CatalogError::RateLimited {
            retry_after_seconds: 7,
        })),
        ..Fake::default()
    };
    assert_eq!(
        run(&index, &limited, &hashes, Freshen::Expired).await,
        RemoteCoverage::RateLimited {
            retry_after_seconds: 7
        }
    );
    let wrong = Fake {
        matched: Some(hashes[1].clone()),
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
