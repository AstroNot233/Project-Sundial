// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The categorized file list an export dialog starts from.

use super::*;

fn group_of<'a>(snapshot: &'a ModpackExportSnapshot, path: &str) -> &'a ExportGroup {
    let file = snapshot
        .files
        .iter()
        .find(|file| file.path == path)
        .unwrap_or_else(|| panic!("{path} is exportable"));
    &snapshot.groups[file.group]
}

#[test]
fn a_snapshot_groups_exportable_files_and_counts_protected_ones() {
    let fixture = Fixture::new(&FILES);
    let snapshot = fixture.snapshot();
    let paths: Vec<&str> = snapshot
        .files
        .iter()
        .map(|file| file.path.as_str())
        .collect();
    assert!(paths.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(!paths.contains(&"logs/latest.log"));
    assert!(!paths.iter().any(|path| path.starts_with(".axl")));
    assert!(snapshot.protected >= 2, "{}", snapshot.protected);
    assert_eq!(
        group_of(&snapshot, "mods/a.jar").category,
        ExportCategory::Mods
    );
    assert_eq!(
        group_of(&snapshot, "mods/b.jar.disabled").category,
        ExportCategory::OldResources
    );
    assert_eq!(
        group_of(&snapshot, "options.txt").category,
        ExportCategory::GameSettings
    );
    let world = group_of(&snapshot, "saves/World/level.dat");
    assert_eq!(world.category, ExportCategory::Worlds);
    assert_eq!(world.entry.as_deref(), Some("saves/World"));
    let pack = group_of(&snapshot, "resourcepacks/pack.zip");
    assert_eq!(pack.entry.as_deref(), Some("resourcepacks/pack.zip"));
}

#[test]
fn groups_follow_category_order_and_are_unique() {
    let fixture = Fixture::new(&FILES);
    let snapshot = fixture.snapshot();
    let keys: Vec<_> = snapshot
        .groups
        .iter()
        .map(|group| (group.category, group.entry.clone()))
        .collect();
    assert!(keys.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn a_snapshot_reports_sources_from_the_last_refresh_only() {
    let fixture = Fixture::new(&FILES);
    let before = fixture.snapshot();
    assert!(
        before
            .files
            .iter()
            .all(|file| file.sources == ExportSources::default())
    );
    fixture.refresh_as_curseforge("mods/a.jar", 200, 300);
    let after = fixture.snapshot();
    let identified: Vec<_> = after
        .files
        .iter()
        .filter(|file| file.sources != ExportSources::default())
        .collect();
    assert_eq!(identified.len(), 1);
    assert_eq!(identified[0].path, "mods/a.jar");
    assert_eq!(
        identified[0].sources,
        ExportSources {
            modrinth: false,
            curseforge: true,
        }
    );
}

#[test]
fn a_modrinth_source_comes_from_the_cached_version_file() {
    let fixture = Fixture::new(&FILES);
    fixture.refresh_as_modrinth("mods/a.jar");
    let snapshot = fixture.snapshot();
    let file = snapshot
        .files
        .iter()
        .find(|file| file.path == "mods/a.jar")
        .unwrap();
    assert_eq!(
        file.sources,
        ExportSources {
            modrinth: true,
            curseforge: false,
        }
    );
}

#[test]
fn a_snapshot_refuses_an_instance_whose_profile_vanished() {
    let fixture = Fixture::new(&FILES);
    let instance = fixture.instance();
    fs::remove_file(fixture.directory.join(".axlprofile")).unwrap();
    let data = crate::desktop::data::DataRoot(fixture.data.clone());
    let error = block_on(fixture.client.export_snapshot(data, instance)).unwrap_err();
    assert!(matches!(error, ModpackExportError::InstanceChanged));
}
