// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;

use axlauncher_storage::{DataDir, Document, Layers, RunMode, directory_id};

use super::*;
use crate::test_support::TempRoot;

fn portable(global: &Path, archive: &Path) -> DataDir {
    let installed = DataDir::isolated(global).unwrap();
    let device_user = installed.layers().device_user().to_owned();
    DataDir::from_resolved_roots(
        Layers::new(global.to_owned(), device_user, archive.to_owned(), None),
        RunMode::Portable,
    )
    .unwrap()
}

fn copy_archive(from: &Path, to: &Path) {
    let source = Document::Archive.path(from);
    let target = Document::Archive.path(to);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::copy(source, target).unwrap();
}

#[test]
fn installed_startup_registers_the_default_archive() {
    let root = TempRoot::new();
    let data = DataDir::isolated(root.path()).unwrap();

    let prepared = prepare(&data).unwrap();

    assert_eq!(prepared.outcome, ArchiveOutcome::Registered);
    assert_eq!(
        prepared.archive_id,
        directory_id::encode(*Uuid::nil().as_bytes())
    );
    let registry: ArchiveRegistry = serde_json::from_slice(
        &fs::read(Document::Archives.path(data.layers().device_user())).unwrap(),
    )
    .unwrap();
    assert_eq!(registry.archives.len(), 1);
    assert_eq!(registry.archives[0].root_path, data.layers().archive());
    assert_eq!(registry.archives[0].mode, ArchiveMode::Installed);
    assert_eq!(prepare(&data).unwrap().outcome, ArchiveOutcome::Unchanged);
}

#[test]
fn a_new_portable_root_registers_a_generated_id() {
    let root = TempRoot::new();
    let global = root.path().join("global");
    let archive = root.path().join("portable");
    let data = portable(&global, &archive);

    let prepared = prepare(&data).unwrap();

    assert_eq!(prepared.outcome, ArchiveOutcome::Registered);
    assert!(directory_id::decode(&prepared.archive_id).is_some());
    assert_ne!(
        prepared.archive_id,
        directory_id::encode(*Uuid::nil().as_bytes())
    );
}

#[test]
fn a_missing_old_archive_means_the_registered_root_moved() {
    let root = TempRoot::new();
    let global = root.path().join("global");
    let old = root.path().join("old");
    let new = root.path().join("new");
    let old_data = portable(&global, &old);
    let id = prepare(&old_data).unwrap().archive_id;
    copy_archive(&old, &new);
    fs::remove_file(Document::Archive.path(&old)).unwrap();
    let new_data = portable(&global, &new);

    let prepared = prepare(&new_data).unwrap();

    assert_eq!(prepared.outcome, ArchiveOutcome::Moved);
    assert_eq!(prepared.archive_id, id);
    let registry: ArchiveRegistry = serde_json::from_slice(
        &fs::read(Document::Archives.path(new_data.layers().device_user())).unwrap(),
    )
    .unwrap();
    assert_eq!(registry.archives.len(), 1);
    assert_eq!(registry.archives[0].root_path, new);
    assert_eq!(registry.archives[0].archive_id, id);
}

#[test]
fn a_live_old_archive_means_the_new_root_is_a_copy() {
    let root = TempRoot::new();
    let global = root.path().join("global");
    let old = root.path().join("old");
    let new = root.path().join("new");
    let old_data = portable(&global, &old);
    let id = prepare(&old_data).unwrap().archive_id;
    copy_archive(&old, &new);
    let new_data = portable(&global, &new);

    let prepared = prepare(&new_data).unwrap();

    assert_eq!(prepared.outcome, ArchiveOutcome::Copied);
    assert_ne!(prepared.archive_id, id);
    let registry: ArchiveRegistry = serde_json::from_slice(
        &fs::read(Document::Archives.path(new_data.layers().device_user())).unwrap(),
    )
    .unwrap();
    assert_eq!(registry.archives.len(), 2);
    assert!(registry.archives.iter().any(|entry| entry.archive_id == id));
    assert!(
        registry
            .archives
            .iter()
            .any(|entry| entry.archive_id == prepared.archive_id)
    );
    let archive: ArchiveDocument =
        serde_json::from_slice(&fs::read(Document::Archive.path(&new)).unwrap()).unwrap();
    assert_eq!(archive.archive_id, prepared.archive_id);
}

#[test]
fn selecting_an_account_preserves_the_archive_envelope() {
    let root = TempRoot::new();
    let data = DataDir::isolated(root.path()).unwrap();
    prepare(&data).unwrap();
    let account = directory_id::encode(*Uuid::new_v4().as_bytes());

    set_selected_account(data.layers().archive(), Some(account.clone())).unwrap();

    let archive = read(data.layers().archive()).unwrap().unwrap();
    assert_eq!(archive.selected_account, Some(account));
    assert_eq!(archive.name, "Default");
}

#[test]
fn another_archive_schema_is_refused_without_rewriting() {
    let root = TempRoot::new();
    let data = DataDir::isolated(root.path()).unwrap();
    let path = Document::Archive.path(data.layers().archive());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let contents = br#"{"schema_version":9}"#;
    fs::write(&path, contents).unwrap();

    assert!(matches!(
        prepare(&data),
        Err(ArchiveError::RefusedSchema { found: 9, .. })
    ));
    assert_eq!(fs::read(path).unwrap(), contents);
}

#[test]
fn an_unreadable_old_archive_never_reassigns_the_registration() {
    let root = TempRoot::new();
    let global = root.path().join("global");
    let old = root.path().join("old");
    let new = root.path().join("new");
    let old_data = portable(&global, &old);
    let id = prepare(&old_data).unwrap().archive_id;
    copy_archive(&old, &new);
    let old_path = Document::Archive.path(&old);
    let new_data = portable(&global, &new);

    for contents in [
        br#"{"schema_version":9}"#.as_slice(),
        br#"{"schema_version":1,"archive_id":"bad","name":"Default"}"#.as_slice(),
        b"{ not json".as_slice(),
    ] {
        fs::write(&old_path, contents).unwrap();
        assert!(matches!(
            prepare(&new_data),
            Err(ArchiveError::RefusedUnreadable { .. })
        ));
        assert_eq!(fs::read(&old_path).unwrap(), contents);
        let registry: ArchiveRegistry = serde_json::from_slice(
            &fs::read(Document::Archives.path(new_data.layers().device_user())).unwrap(),
        )
        .unwrap();
        assert_eq!(registry.archives.len(), 1);
        assert_eq!(registry.archives[0].archive_id, id);
        assert_eq!(registry.archives[0].root_path, old);
    }
}
