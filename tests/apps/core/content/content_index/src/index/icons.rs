// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::{DataDir, DataPath};

use super::*;
use crate::{Platform, ProjectRecord, VersionRef};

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
    let project = ProjectRef::new(Platform::Modrinth, "example");
    assert!(index.icon_needs(&project, URL).unwrap());
    index
        .store_icon(&project, URL, PreparedIcon::from_bytes(PNG.to_vec()))
        .unwrap();
    let path = index.project_icon(&project).unwrap().unwrap();
    let expected = format!("{}.png", hex::encode(Md5::digest(b"modrinth:example")));
    assert_eq!(path, data.path(DataPath::ContentIcons).join(expected));
    assert_eq!(std::fs::read(&path).unwrap(), PNG);
    assert!(!index.icon_needs(&project, URL).unwrap());
    let changed = "https://example.invalid/b";
    assert!(index.icon_needs(&project, changed).unwrap());
    index
        .store_icon(&project, changed, PreparedIcon::Refused)
        .unwrap();
    assert!(!index.icon_needs(&project, changed).unwrap());
    assert!(index.project_icon(&project).unwrap().is_none());
    assert!(index.collect().unwrap());
    assert!(!path.exists());
}

#[test]
fn an_incomplete_project_replacement_leaves_its_previous_icon() {
    let directory = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(directory.path()).unwrap();
    let index = ContentIndex::new(&data);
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
        std::fs::read(index.project_icon(&project.reference).unwrap().unwrap()).unwrap(),
        PNG
    );
}
