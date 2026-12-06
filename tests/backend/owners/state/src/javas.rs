// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::test_support::TempRoot;

#[test]
fn registrations_and_preferences_round_trip_separately() {
    let root = TempRoot::new();
    let manual = root.path().join("jdk21/bin/java");
    let other = root.path().join("other-jdk21/bin/java");
    update(root.path(), |javas| {
        javas.add(manual.clone(), 21);
        javas.set_preferred(21, Some(manual.clone()));
        javas.set_preferred(21, Some(other.clone()));
        javas.set_profile_preference("profile", Some(manual.clone()));
    })
    .unwrap();

    let loaded = load(root.path()).unwrap();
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
    let manual = root.path().join("jdk21/bin/java");
    let other = root.path().join("jdk8/bin/java");
    update(root.path(), |javas| {
        javas.add(manual.clone(), 21);
        javas.set_preferred(21, Some(manual.clone()));
        javas.set_preferred(8, Some(other.clone()));
        javas.set_profile_preference("profile", Some(manual.clone()));
        assert!(javas.remove(&manual));
    })
    .unwrap();

    let loaded = load(root.path()).unwrap();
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
    let edits: Vec<_> = (0..8)
        .map(|index| {
            let root = root.path().to_owned();
            std::thread::spawn(move || register_fixture(&root, index))
        })
        .collect();
    for edit in edits {
        edit.join().unwrap();
    }
    assert_eq!(load(root.path()).unwrap().paths().count(), 8);
}

fn register_fixture(root: &Path, index: u32) {
    update(root, |javas| javas.add(root.join(index.to_string()), 21)).unwrap();
}

#[test]
fn another_schema_is_never_replaced() {
    let root = TempRoot::new();
    let path = Document::JavaCatalog.path(root.path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let document = br#"{"schema_version": 9}"#;
    fs::write(&path, document).unwrap();

    let error = update(root.path(), |_| ()).unwrap_err();
    assert!(matches!(error, JavasError::RefusedSchema { found: 9, .. }));
    assert_eq!(fs::read(path).unwrap(), document);
}

#[test]
fn old_automatic_choices_do_not_become_preferred_runtimes() {
    let root = TempRoot::new();
    let path = Document::JavaCatalog.path(root.path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        path,
        br#"{"schema_version":1,"chosen":[{"major_version":21,"full_version":"21.0.7","architecture":"amd64","path":"managed/bin/java"}],"discovered":{}}"#,
    )
    .unwrap();

    assert!(load(root.path()).is_err());
}

#[test]
fn another_java_schema_is_refused() {
    let root = TempRoot::new();
    let path = Document::JavaCatalog.path(root.path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        path,
        br#"{"schema_version":1,"manual":["external/bin/java"]}"#,
    )
    .unwrap();

    assert!(matches!(
        load(root.path()),
        Err(JavasError::RefusedSchema { found: 1, .. })
    ));
}
