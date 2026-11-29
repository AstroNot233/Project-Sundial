// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn data_pack_filter_survives_pagination_as_a_project_type_facet() {
    let request = search_request(
        "terralith".into(),
        Some(ProjectKind::DataPack),
        Some(SearchSort::Downloads),
        16,
    )
    .unwrap();
    assert_eq!(request.parameters(), ("terralith", 16, PAGE_SIZE));
    assert_eq!(request.facets.len(), 1);
    assert_eq!(request.facets[0].len(), 1);
    assert_eq!(
        request.facets[0][0].expression(request.method),
        "project_type:datapack"
    );
    assert_eq!(request.sort().as_str(), "downloads");
}

#[test]
fn search_projection_uses_all_returned_types_when_present() {
    let project = project_hit(ProjectHit {
        project_id: "P1OZGk5p".into(),
        slug: "test-plugin".into(),
        title: "Test Plugin".into(),
        description: String::new(),
        project_type: "mod".into(),
        all_project_types: vec!["plugin".into()],
        icon_url: None,
        downloads: 0,
        author: None,
        license: None,
        client_side: None,
        server_side: None,
        date_modified: None,
        featured_gallery: None,
        display_categories: Vec::new(),
        versions: Vec::new(),
    });
    assert_eq!(project.kinds, [ProjectKind::Plugin]);
}
