// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn project() -> ProjectRecord {
    ProjectRecord {
        reference: ProjectRef::new(Platform::Modrinth, "project"),
        slug: "example-mod".into(),
        name: "Example Mod".into(),
        authors: vec!["Author".into()],
        icon_url: Some("https://example.invalid/icon.png".into()),
        latest: Some(VersionRef::new(Platform::Modrinth, "latest")),
    }
}

fn version(id: &str, label: &str) -> VersionRecord {
    VersionRecord {
        reference: VersionRef::new(Platform::Modrinth, id),
        project: project().reference,
        label: label.into(),
        channel: Channel::Beta,
        published_at: 123,
        primary_sha1: None,
        file_name: Some(format!("example-{label}.jar")),
        loaders: vec!["fabric".into()],
        game_versions: vec!["1.21.11".into()],
    }
}

#[test]
fn summaries_keep_identity_presentation_and_compatibility_fields() {
    let record = project();
    let summary = ProjectSummary::from(&record);
    assert_eq!(summary.reference, record.reference);
    assert_eq!(summary.slug, record.slug);
    assert_eq!(summary.name, record.name);
    assert_eq!(summary.authors, record.authors);

    let record = version("latest", "1.2");
    let summary = VersionSummary::from(&record);
    assert_eq!(summary.reference, record.reference);
    assert_eq!(summary.label, record.label);
    assert_eq!(summary.channel, record.channel);
    assert_eq!(summary.published_at, record.published_at);
    assert_eq!(summary.loaders, record.loaders);
    assert_eq!(summary.game_versions, record.game_versions);
}

#[test]
fn catalog_details_expose_the_project_reference_and_version_labels() {
    let mut entry = ContentEntry::local("mods/example.jar", 42, None, true, UpdateState::Unchecked);
    assert_eq!(entry.catalog_details().project, None);

    let project = project();
    let reference = project.reference.clone();
    entry.identify(Description {
        platform: Some(Platform::Modrinth),
        project: Some(project),
        installed: Some(version("installed", "1.0")),
        latest: Some(version("latest", "1.2")),
        update_checked: true,
        update_stale: true,
        update: Some(version("compatible", "1.1")),
        ..Description::default()
    });

    let details = entry.catalog_details();
    assert_eq!(details.project, Some(&reference));
    assert_eq!(details.project_name, Some("Example Mod"));
    assert_eq!(details.authors, ["Author"]);
    assert_eq!(details.installed, Some("1.0"));
    assert_eq!(details.latest, Some("1.2"));
    assert!(
        matches!(details.update, UpdateState::Available { version, stale: true }
        if version.reference.id() == "compatible" && version.label == "1.1")
    );
}
