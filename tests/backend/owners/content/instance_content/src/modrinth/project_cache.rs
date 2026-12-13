// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_domain::ResourceKind;

#[tokio::test]
async fn authors_and_project_wide_latest_replace_together_after_success() {
    let (_root, index) = index();
    let hashes = [hash(2)];
    let catalog = Fake {
        matched: hashes.to_vec(),
        ..Fake::default()
    };
    assert_eq!(
        run(&index, &catalog, &hashes, Freshen::Expired).await,
        RemoteCoverage::Modrinth
    );
    let first = index
        .session()
        .unwrap()
        .describe(&hashes, None)
        .unwrap()
        .remove(0);
    assert_eq!(
        first.project.as_ref().unwrap().authors,
        ["owner", "alpha", "beta", "charlie"]
    );
    assert_eq!(first.latest.as_ref().unwrap().label, "latest");
    let failure = Fake {
        failing_team_check: Some(1),
        ..Fake::default()
    };
    assert_eq!(
        run(&index, &failure, &hashes, Freshen::All).await,
        RemoteCoverage::Offline
    );
    assert_eq!(
        index.session().unwrap().describe(&hashes, None).unwrap(),
        [first]
    );
    let organization = Fake {
        group: true,
        ..Fake::default()
    };
    assert_eq!(
        run(&index, &organization, &hashes, Freshen::All).await,
        RemoteCoverage::Modrinth
    );
    assert_eq!(
        index.session().unwrap().describe(&hashes, None).unwrap()[0]
            .project
            .as_ref()
            .unwrap()
            .authors,
        ["Studio"]
    );
}

#[tokio::test]
async fn resource_packs_are_identified_without_a_mod_loader_check() {
    let (_root, index) = index();
    let digest = hash(2);
    let catalog = Fake {
        matched: vec![digest.clone()],
        ..Fake::default()
    };
    let target = Target::new(vec!["fabric".into()], "1.21.11".into(), Channel::Release);
    let pack = LocalHash::new(
        digest.clone(),
        ResourceKind::ResourcePack,
        "textures.zip".into(),
        None,
        None,
    );
    assert_eq!(
        run_hashes(
            &index,
            &catalog,
            [pack],
            Freshen::Expired,
            Some(&target),
            None::<&UnusedCurseForge>,
        )
        .await,
        RemoteCoverage::Modrinth
    );
    assert!(catalog.compatible_requests.lock().unwrap().is_empty());
    let entry = index
        .session()
        .unwrap()
        .describe(&[digest], Some(&target))
        .unwrap()
        .remove(0);
    assert_eq!(entry.platform, Some(Platform::Modrinth));
    assert_eq!(entry.installed.unwrap().label, "installed");
    assert!(!entry.update_checked);
}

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
