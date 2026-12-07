// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::test_support::TempRoot;

#[test]
fn registrations_and_preferences_round_trip_separately() {
    let root = TempRoot::new();
    let data = DataDir::isolated(root.path()).unwrap();
    let manual = root.path().join("jdk21/bin/java");
    let other = root.path().join("other-jdk21/bin/java");
    update(&data, |javas| {
        javas.add(manual.clone(), 21);
        javas.set_preferred(21, Some(manual.clone()));
        javas.set_preferred(21, Some(other.clone()));
        javas.set_profile_preference("profile", Some(manual.clone()));
    })
    .unwrap();

    let loaded = load(&data).unwrap();
    assert_eq!(loaded.paths().collect::<Vec<_>>(), [manual.as_path()]);
    assert_eq!(
        loaded.preferred().collect::<Vec<_>>(),
        [(21, other.as_path())]
    );
    assert_eq!(loaded.profile_preference("profile"), Some(manual.as_path()));
}

#[test]
fn removing_a_manual_entry_clears_preferences_for_that_path() {
    let root = TempRoot::new();
    let data = DataDir::isolated(root.path()).unwrap();
    let manual = root.path().join("jdk21/bin/java");
    let other = root.path().join("jdk8/bin/java");
    update(&data, |javas| {
        javas.add(manual.clone(), 21);
        javas.set_preferred(21, Some(manual.clone()));
        javas.set_preferred(8, Some(other.clone()));
        javas.set_profile_preference("profile", Some(manual.clone()));
        assert!(javas.remove(&manual));
    })
    .unwrap();

    let loaded = load(&data).unwrap();
    assert_eq!(loaded.paths().count(), 0);
    assert_eq!(
        loaded.preferred().collect::<Vec<_>>(),
        [(8, other.as_path())]
    );
    assert_eq!(loaded.profile_preference("profile"), None);
}

#[test]
fn concurrent_catalog_edits_preserve_each_registration() {
    let root = TempRoot::new();
    let data = DataDir::isolated(root.path()).unwrap();
    let edits: Vec<_> = (0..8)
        .map(|index| {
            let data = data.clone();
            std::thread::spawn(move || register_fixture(&data, index))
        })
        .collect();
    for edit in edits {
        edit.join().unwrap();
    }
    assert_eq!(load(&data).unwrap().paths().count(), 8);
}

fn register_fixture(data: &DataDir, index: u32) {
    update(data, |javas| {
        javas.add(data.identity().join(index.to_string()), 21)
    })
    .unwrap();
}

#[test]
fn another_schema_is_never_replaced() {
    let root = TempRoot::new();
    let data = DataDir::isolated(root.path()).unwrap();
    fs::create_dir_all(data.document(Document::JavaCatalog).parent().unwrap()).unwrap();
    let path = data.document(Document::JavaCatalog);
    let document = br#"{"schema_version": 9}"#;
    fs::write(&path, document).unwrap();

    let error = update(&data, |_| ()).unwrap_err();
    assert!(matches!(error, JavasError::RefusedSchema { found: 9, .. }));
    assert_eq!(fs::read(path).unwrap(), document);
}

#[test]
fn old_automatic_choices_do_not_become_preferred_runtimes() {
    let root = TempRoot::new();
    let data = DataDir::isolated(root.path()).unwrap();
    fs::create_dir_all(data.document(Document::JavaCatalog).parent().unwrap()).unwrap();
    fs::write(
        data.document(Document::JavaCatalog),
        br#"{"schema_version":1,"chosen":[{"major_version":21,"full_version":"21.0.7","architecture":"amd64","path":"managed/bin/java"}],"discovered":{}}"#,
    )
    .unwrap();

    assert_eq!(load(&data).unwrap().preferred().count(), 0);
}

#[test]
fn an_invalid_installation_catalog_is_preserved() {
    let root = TempRoot::new();
    let data = DataDir::isolated(root.path()).unwrap();
    fs::create_dir_all(data.document(Document::JavaCatalog).parent().unwrap()).unwrap();
    fs::write(
        data.document(Document::JavaCatalog),
        br#"{"schema_version":1,"installations":["external/bin/java"]}"#,
    )
    .unwrap();

    assert!(matches!(load(&data), Err(JavasError::Parse { .. })));
}

#[test]
fn relocation_keeps_preferences_attached_to_the_rewritten_registration() {
    let previous = PathBuf::from("before/bin/java");
    let current = PathBuf::from("after/bin/java");
    let wrong = PathBuf::from("wrong-major/bin/java");
    let root = Uuid::new_v4();
    let mut saved = Javas::default();
    saved.add(previous.clone(), 21);
    saved.add(wrong.clone(), 8);
    saved.set_preferred(21, Some(previous.clone()));
    saved.set_profile_preference("profile", Some(previous.clone()));
    saved.set_minecraft_preference(root, "version", Some(previous.clone()));
    saved.relocate_paths(|path, major| {
        (path == previous && major == Some(21)).then(|| current.clone())
    });
    assert!(saved.contains(&wrong));
    assert!(!saved.contains(&previous));
    assert!(saved.contains(&current));
    assert_eq!(saved.preferred().next(), Some((21, current.as_path())));
    assert_eq!(saved.profile_preference("profile"), Some(current.as_path()));
    assert_eq!(
        saved.minecraft_preference(root, "version"),
        Some(current.as_path())
    );
}
