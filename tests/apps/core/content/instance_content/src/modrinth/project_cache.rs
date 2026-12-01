// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[tokio::test]
async fn authors_and_project_wide_latest_replace_together_after_success() {
    let (_root, index) = index();
    let hashes = [hash(2)];
    let catalog = Fake {
        matched: Some(hashes[0].clone()),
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
        team_fails: true,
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
