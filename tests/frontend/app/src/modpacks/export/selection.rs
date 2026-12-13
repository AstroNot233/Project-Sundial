// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::modpacks::{ExportCategory, ExportGroup, ExportSources};
use axlauncher_ui::CheckboxState;

use super::*;

fn candidate(path: &str, group: usize, follows_group: bool) -> ExportCandidate {
    ExportCandidate {
        path: path.into(),
        size: 10,
        group,
        follows_group,
        sources: ExportSources::default(),
    }
}

fn snapshot() -> ModpackExportSnapshot {
    ModpackExportSnapshot {
        groups: vec![
            ExportGroup {
                category: ExportCategory::Mods,
                entry: None,
            },
            ExportGroup {
                category: ExportCategory::Worlds,
                entry: Some("saves/World".into()),
            },
        ],
        files: vec![
            candidate("mods/a.jar", 0, true),
            candidate("mods/.connector/b.jar", 0, false),
            candidate("saves/World/level.dat", 1, true),
            candidate("saves/World/region/r.0.0.mca", 1, true),
        ],
        protected: 0,
        skipped: 0,
        warnings: Vec::new(),
    }
}

#[test]
fn a_new_selection_follows_the_default_categories() {
    let snapshot = snapshot();
    let draft = ExportDraft::new(&snapshot);
    assert_eq!(draft.selected_paths(&snapshot.files), ["mods/a.jar"]);
    assert!(!draft.has_manual_changes());
}

#[test]
fn manual_changes_survive_category_changes_until_restored() {
    let snapshot = snapshot();
    let files = &snapshot.files;
    let mut draft = ExportDraft::new(&snapshot);
    draft.set_files([&files[0]], false);
    draft.set_files([&files[1]], true);
    draft.set_groups([0], false);
    draft.set_groups([0], true);
    assert_eq!(draft.selected_paths(files), ["mods/.connector/b.jar"]);
    draft.restore();
    assert_eq!(draft.selected_paths(files), ["mods/a.jar"]);
}

#[test]
fn a_tally_reports_partial_selection() {
    let snapshot = snapshot();
    let mut draft = ExportDraft::new(&snapshot);
    draft.set_groups([1], true);
    draft.set_files([&snapshot.files[3]], false);
    let world = draft.tally(files_below(&snapshot.files, "saves"));
    assert_eq!(world.selected, 1);
    assert_eq!(world.total, 2);
    assert_eq!(world.bytes, 10);
    assert_eq!(world.total_bytes, 20);
    assert_eq!(world.state(), CheckboxState::Indeterminate);
}

#[test]
fn a_folder_lists_its_subfolders_before_its_files() {
    let snapshot = snapshot();
    let root = folder_entries(&snapshot.files, "");
    assert_eq!(
        root,
        [
            FolderEntry::Folder {
                name: "mods",
                path: "mods".into(),
            },
            FolderEntry::Folder {
                name: "saves",
                path: "saves".into(),
            },
        ]
    );
    let world = folder_entries(&snapshot.files, "saves/World");
    assert_eq!(
        world,
        [
            FolderEntry::Folder {
                name: "region",
                path: "saves/World/region".into(),
            },
            FolderEntry::File(&snapshot.files[2]),
        ]
    );
    assert_eq!(files_below(&snapshot.files, "save").count(), 0);
}

#[test]
fn a_search_matches_every_word_ignoring_case() {
    let snapshot = snapshot();
    let found: Vec<_> = search(&snapshot.files, "WORLD mca")
        .map(|file| file.path.as_str())
        .collect();
    assert_eq!(found, ["saves/World/region/r.0.0.mca"]);
}
