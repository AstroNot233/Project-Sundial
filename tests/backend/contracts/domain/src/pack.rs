// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use serde::de::value::{Error, StrDeserializer};

use super::*;
use crate::content::Platform;

#[test]
fn pack_paths_retain_portable_relative_names() {
    for path in [
        "config/.settings",
        "config/.axlpack",
        "saves/世界/level.dat",
    ] {
        assert_eq!(PackPath::parse(path).unwrap().as_str(), path);
    }
    for path in [
        "",
        "/mods/a.jar",
        "mods//a.jar",
        "mods/../a.jar",
        "mods\\a.jar",
        "mods/LPT0.jar",
        "mods/CON\u{a0}.jar",
        "config/spaces ",
        ".AXLPACK/settings",
        "AXLauncher/pack-lock.json",
    ] {
        assert!(PackPath::parse(path).is_err(), "{path:?}");
        assert!(PackPath::deserialize(StrDeserializer::<Error>::new(path)).is_err());
    }
}

#[test]
fn pack_links_require_matching_providers_and_a_pinned_archive() {
    let mut link = PackLink {
        project: ProjectRef::new(Platform::Modrinth, "project"),
        version: VersionRef::new(Platform::Modrinth, "version"),
        version_label: "1.0".into(),
        file_name: "example.mrpack".into(),
        archive_sha1: "a".repeat(40),
        options: BTreeSet::new(),
    };
    assert!(link.validate().is_ok());
    link.project = ProjectRef::new(Platform::CurseForge, 12);
    assert!(link.validate().is_err());
    link.version = VersionRef::new(Platform::CurseForge, 345);
    link.archive_sha1 = "x".repeat(40);
    assert!(link.validate().is_err());
}

#[test]
fn pack_locks_reject_disabled_keys() {
    let lock = PackLock {
        files: BTreeMap::from([(
            PackPath::parse("mods/example.jar.disabled").unwrap(),
            LockedFile {
                sha1: "a".repeat(40),
                size: 10,
                origin: None,
                option: None,
                preserved: false,
            },
        )]),
    };
    assert!(lock.validate().is_err());
}
