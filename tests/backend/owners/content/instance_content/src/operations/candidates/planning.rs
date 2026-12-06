// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::operations::compatible_versions;

#[tokio::test]
async fn modrinth_queries_once_without_a_channel_filter_for_planning() {
    let catalog = Catalog::default();
    let project = ProjectRef::new(Platform::Modrinth, "example");
    let target = Target::new(vec!["fabric".into()], "1.20.1".into(), Channel::Release);
    let versions = compatible_versions(Some(&catalog), &catalog, &project, &target)
        .await
        .unwrap();
    assert_eq!(
        versions
            .iter()
            .map(|version| version.record.reference.id())
            .collect::<Vec<_>>(),
        ["beta", "new", "old"]
    );
    let requests = catalog.modrinth.into_inner().unwrap();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.game_versions, ["1.20.1"]);
    assert_eq!(request.loaders, ["fabric"]);
    assert!(request.version_type.is_none());
}
