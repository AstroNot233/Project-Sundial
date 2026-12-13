use axlauncher_content_index::{Channel, Dependency, ProjectRecord, VersionRecord};
// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn pack_owned_paths_keep_their_lock_after_local_modification() {
    use axlauncher_domain::pack::{LockedFile, PackLock, PackPath};
    let sha1 = "a9993e364706816aba3e25717850c26c9cd0d89d";
    let lock = PackLock {
        files: BTreeMap::from([(
            PackPath::parse("mods/pack.jar").unwrap(),
            LockedFile {
                sha1: sha1.into(),
                size: 3,
                origin: None,
                option: None,
                preserved: false,
            },
        )]),
    };
    let mut entry = ContentEntry::local(
        "mods/pack.jar.disabled",
        ResourceKind::Mod,
        3,
        Some(sha1.parse().unwrap()),
        false,
        UpdateState::Unchecked,
    );
    entry.apply_pack_lock(Some(&lock), "mods/pack.jar");
    assert_eq!(entry.pack, PackOwnership::Pack);
    assert_eq!(entry.update, UpdateState::NotApplicable);
    entry.sha1 = Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".parse().unwrap());
    entry.apply_pack_lock(Some(&lock), "mods/pack.jar");
    assert_eq!(entry.pack, PackOwnership::Modified);
    assert!(entry.pack.is_locked());
    entry.identify(Description {
        update_checked: true,
        update: Some(version("new", "2.0")),
        ..Description::default()
    });
    assert_eq!(entry.update, UpdateState::NotApplicable);
    assert_eq!(
        PackOwnership::from_lock(Some(&lock), "mods/user.jar", None),
        PackOwnership::User
    );
}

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
        dependencies: Vec::new(),
        files: Vec::new(),
    }
}

#[test]
fn only_enabled_installed_versions_count_as_dependents() {
    let project = project();
    let mut dependent_version = version("installed", "1.0");
    dependent_version.dependencies = vec![Dependency {
        project: Some(project.reference.clone()),
        version: None,
        kind: DependencyKind::Required,
    }];
    let mut enabled = ContentEntry::local(
        "mods/enabled.jar",
        ResourceKind::Mod,
        1,
        None,
        true,
        UpdateState::Unchecked,
    );
    enabled.version = Some(VersionSummary::from(&dependent_version));
    let mut disabled = ContentEntry::local(
        "mods/disabled.jar.disabled",
        ResourceKind::Mod,
        1,
        None,
        false,
        UpdateState::Unchecked,
    );
    disabled.version = enabled.version.clone();
    let mut target = ContentEntry::local(
        "mods/example.jar",
        ResourceKind::Mod,
        1,
        None,
        true,
        UpdateState::Unchecked,
    );
    target.project = Some(ProjectSummary::from(&project));
    target.version = Some(VersionSummary::from(&version("target", "1.2")));
    let mut entries = [enabled, disabled, target];
    assert_eq!(
        required_by(&entries, &project.reference),
        ["mods/enabled.jar"]
    );
    apply_dependents(&mut entries);
    assert_eq!(entries[2].required_by, ["mods/enabled.jar"]);

    let version = VersionSummary::from(&dependent_version);
    assert!(missing_required(&enabled_projects(&entries), &version).is_empty());
    entries[2].enabled = false;
    assert_eq!(
        missing_required(&enabled_projects(&entries), &version),
        [project.reference]
    );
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
    let mut entry = ContentEntry::local(
        "mods/example.jar",
        ResourceKind::Mod,
        42,
        None,
        true,
        UpdateState::Unchecked,
    );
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
