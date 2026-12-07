// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, VersionRef};
use axlauncher_storage::{DataDir, DataPath};

use super::*;
use crate::{ContentIndex, ProjectRecord};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nmock";
const URL: &str = "https://example.invalid/a";

#[test]
fn formats_are_sniffed_from_the_image_signature() {
    for (bytes, format) in [
        (PNG, IconFormat::Png),
        (b"\xff\xd8\xff", IconFormat::Jpeg),
        (b"GIF87a", IconFormat::Gif),
        (b"RIFF\x10\x00\x00\x00WEBP", IconFormat::Webp),
    ] {
        assert_eq!(IconFormat::sniff(bytes), Some(format));
    }
    assert_eq!(IconFormat::sniff(b"<svg/>"), None);
}

#[test]
fn icons_use_the_project_digest_and_follow_source_changes() {
    let directory = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(directory.path()).unwrap();
    let index = ContentIndex::new(&data);
    let index = index.session().unwrap();
    let project = ProjectRef::new(Platform::Modrinth, "example");
    assert!(
        index
            .icon_needs(&[(project.clone(), URL.into())])
            .unwrap()
            .contains(&project)
    );
    index
        .store_icon(&project, URL, PreparedIcon::from_bytes(PNG.to_vec()))
        .unwrap();
    let path = index
        .project_icons(std::slice::from_ref(&project))
        .unwrap()
        .remove(&project)
        .unwrap();
    let expected = format!("{}.png", hex::encode(Md5::digest(b"modrinth:example")));
    assert_eq!(
        path,
        index_root(
            data.path(DataPath::ContentIcons),
            data.path(DataPath::ContentIndex)
        )
        .join(expected)
    );
    assert_eq!(std::fs::read(&path).unwrap(), PNG);
    assert!(
        !index
            .icon_needs(&[(project.clone(), URL.into())])
            .unwrap()
            .contains(&project)
    );
    let changed = "https://example.invalid/b";
    assert!(
        index
            .icon_needs(&[(project.clone(), changed.into())])
            .unwrap()
            .contains(&project)
    );
    verify_icon_replacement(&index, &project, &path, changed);
}

fn verify_icon_replacement(
    index: &IndexSession<'_>,
    project: &ProjectRef,
    path: &std::path::Path,
    changed: &str,
) {
    index
        .store_icon(
            project,
            changed,
            PreparedIcon::from_bytes(b"GIF89a".to_vec()),
        )
        .unwrap();
    assert!(!path.exists());
    let replacement = index.project_icons(std::slice::from_ref(project)).unwrap();
    let replacement = &replacement[project];
    assert_eq!(std::fs::read(replacement).unwrap(), b"GIF89a");
    index
        .store_icon(project, changed, PreparedIcon::Refused)
        .unwrap();
    assert!(!replacement.exists());
    assert!(
        !index
            .icon_needs(&[(project.clone(), changed.into())])
            .unwrap()
            .contains(project)
    );
    assert!(
        index
            .project_icons(std::slice::from_ref(project))
            .unwrap()
            .is_empty()
    );
    assert!(index.collect().unwrap());
    assert!(!path.exists());
}

#[test]
fn collecting_one_index_keeps_icons_owned_by_another_index_in_the_same_cache() {
    let root = tempfile::tempdir().unwrap();
    let first = DataDir::isolated(root.path().join("first")).unwrap();
    let second = DataDir::from_resolved_roots(
        first.mode(),
        root.path().join("second"),
        root.path().join("second/.axolotl"),
        first.path(DataPath::Cache).to_owned(),
        first.path(DataPath::Temp).to_owned(),
    )
    .unwrap();
    let first_index = ContentIndex::new(&first);
    let second_index = ContentIndex::new(&second);
    let first = first_index.session().unwrap();
    let second = second_index.session().unwrap();
    let project = ProjectRef::new(Platform::Modrinth, "example");
    let projects = std::slice::from_ref(&project);
    first
        .store_icon(&project, URL, PreparedIcon::from_bytes(PNG.to_vec()))
        .unwrap();
    second
        .store_icon(&project, URL, PreparedIcon::from_bytes(PNG.to_vec()))
        .unwrap();
    let first_icons = first.project_icons(projects).unwrap();
    let second_icons = second.project_icons(projects).unwrap();
    assert_ne!(first_icons[&project], second_icons[&project]);
    assert!(first.collect().unwrap());
    assert!(!first_icons[&project].exists());
    assert!(second_icons[&project].is_file());
}

#[test]
fn an_incomplete_project_replacement_leaves_its_previous_icon() {
    let directory = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(directory.path()).unwrap();
    let index = ContentIndex::new(&data);
    let index = index.session().unwrap();
    let reference = ProjectRef::new(Platform::Modrinth, "example");
    let mut project = ProjectRecord {
        reference,
        slug: "example".into(),
        name: "Example".into(),
        authors: vec![],
        icon_url: Some(URL.into()),
        latest: None,
    };
    index
        .replace_project(
            &project,
            &[],
            &[],
            Some(PreparedIcon::from_bytes(PNG.to_vec())),
        )
        .unwrap();
    project.latest = Some(VersionRef::new(Platform::Modrinth, "missing"));
    assert!(matches!(
        index.replace_project(&project, &[], &[], Some(PreparedIcon::Refused)),
        Err(IndexError::Incomplete)
    ));
    assert_eq!(
        std::fs::read(
            index
                .project_icons(std::slice::from_ref(&project.reference))
                .unwrap()
                .remove(&project.reference)
                .unwrap()
        )
        .unwrap(),
        PNG
    );
}

#[test]
fn project_replacement_without_icon_bytes_preserves_the_cached_icon() {
    let directory = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(directory.path()).unwrap();
    let index = ContentIndex::new(&data);
    let session = index.session().unwrap();
    let mut project = ProjectRecord {
        reference: ProjectRef::new(Platform::Modrinth, "example"),
        slug: "example".into(),
        name: "Example".into(),
        authors: vec![],
        icon_url: Some(URL.into()),
        latest: None,
    };
    let projects = [project.reference.clone()];
    session
        .replace_project(
            &project,
            &[],
            &[],
            Some(PreparedIcon::from_bytes(PNG.to_vec())),
        )
        .unwrap();
    let cached = session.project_icons(&projects).unwrap();
    project.icon_url = Some("https://example.invalid/new.png".into());
    session.replace_project(&project, &[], &[], None).unwrap();
    assert_eq!(session.project_icons(&projects).unwrap(), cached);
    let needed = session
        .icon_needs(&[(project.reference.clone(), project.icon_url.clone().unwrap())])
        .unwrap();
    assert!(needed.contains(&project.reference));
    project.icon_url = None;
    session.replace_project(&project, &[], &[], None).unwrap();
    assert!(session.project_icons(&projects).unwrap().is_empty());
    assert!(!cached[&project.reference].exists());
}
