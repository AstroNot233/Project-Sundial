// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn data_pack_filter_survives_pagination_as_a_project_type_facet() {
    let request = search_request(
        "terralith".into(),
        ProjectKind::DataPack,
        SearchOrder::Downloads,
        None,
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
fn instance_search_requires_the_exact_version_and_any_supported_loader() {
    use axlauncher_content_index::{Channel, Target};

    let target = SearchTarget::from_instance(Target::new(
        vec!["quilt".into(), "fabric".into()],
        "1.21.1".into(),
        Channel::Release,
    ));
    let request = search_request(
        "example".into(),
        ProjectKind::Mod,
        SearchOrder::Automatic,
        Some(&target),
        0,
    )
    .unwrap();
    let facets: Vec<Vec<_>> = request
        .facets
        .iter()
        .map(|group| {
            group
                .iter()
                .map(|facet| facet.expression(request.method))
                .collect()
        })
        .collect();
    assert_eq!(
        facets,
        [
            vec!["project_type:mod"],
            vec!["versions:1.21.1"],
            vec!["categories:quilt", "categories:fabric"]
        ]
    );
}

#[test]
fn local_alias_requires_game_and_loader_on_the_same_release() {
    use axlauncher_content_index::{Channel, Target};

    let target = SearchTarget::from_instance(Target::new(
        vec!["fabric".into()],
        "1.21.1".into(),
        Channel::Release,
    ));
    let version = |game: &str, loader: &str| Version {
        id: "lPghydfa".into(),
        project_id: "LNytGWDc".into(),
        name: "Example".into(),
        version_number: "1".into(),
        version_type: axlauncher_spi::modrinth::VersionType::Release,
        date_published: "2026-02-01T00:00:00Z".into(),
        game_versions: vec![game.into()],
        loaders: vec![loader.into()],
        files: Vec::new(),
        changelog: None,
        changelog_url: None,
        author_id: None,
        status: None,
        featured: None,
        downloads: None,
        dependencies: Vec::new(),
    };
    assert!(!version_matches_target(
        &version("1.21.1", "neoforge"),
        &target
    ));
    assert!(!version_matches_target(
        &version("1.20.1", "fabric"),
        &target
    ));
    assert!(version_matches_target(
        &version("1.21.1", "fabric"),
        &target
    ));
}

fn project_fixture() -> ProjectHit {
    ProjectHit {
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
    }
}

#[test]
fn search_projection_uses_all_returned_types_when_present() {
    let project = project_hit(project_fixture(), Provider::Modrinth);
    assert_eq!(project.kinds, [ProjectKind::Plugin]);
}

#[tokio::test]
async fn counterpart_metadata_is_loaded_for_the_exact_provider_and_its_own_downloads() {
    use axlauncher_domain::content::{Platform, ProjectRef};

    let mut project = project_hit(project_fixture(), Provider::Modrinth);
    let pairs = PairMap::from_pairs(&[(
        ProjectRef::new(Platform::Modrinth, &project.id),
        ProjectRef::new(Platform::CurseForge, 42),
    )]);
    project.identify(&pairs);
    let reference = project.source_ref();
    let other = pairs
        .details(&reference, async |source, id| {
            assert_eq!(source, Provider::CurseForge);
            assert_eq!(id, "42");
            let mut hit = project_fixture();
            hit.project_id = id.to_owned();
            hit.downloads = 940;
            Ok(project_hit(hit, source))
        })
        .await
        .unwrap();
    assert_eq!(
        project.counterpart,
        Some((Provider::CurseForge, "42".into()))
    );
    assert_eq!(project.downloads, Some(0));
    assert_eq!(other.downloads, Some(940));
    assert!(
        pairs
            .details(&reference, async |_, _| Err::<ProjectSummary, _>(
                "unavailable".into()
            ))
            .await
            .is_none()
    );
}
