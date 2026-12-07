// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn native_root_registrations_keep_their_identity_across_updates() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let path = root.path().join("minecraft");
    let registration = MinecraftRoot::new(path.clone());
    let id = registration.id();
    update_locations(&data, |locations| {
        locations.add_minecraft_root(registration);
        Ok(())
    })
    .unwrap();
    let reloaded = load_locations(&data).unwrap();
    let stored = reloaded.minecraft_roots().next().unwrap();
    assert_eq!(stored.id(), id);
    assert_eq!(stored.path(), path);
    let removed = update_locations(&data, |locations| {
        locations.remove_minecraft_root(id);
        Ok(())
    })
    .unwrap();
    assert_eq!(removed.locations.minecraft_roots().len(), 0);
}

#[test]
fn fixed_workspaces_reject_a_workspace_field_without_rewriting_the_document() {
    let root = tempfile::tempdir().unwrap();
    for mode in [RunMode::Isolated, RunMode::Portable] {
        let path = root.path().to_owned();
        let data = DataDir::from_resolved_roots(
            mode,
            path.clone(),
            path.clone(),
            path.join("cache"),
            path.join("tmp"),
        )
        .unwrap();
        let document = data.document(Document::Locations);
        let bytes = br#"{"schema_version":1,"workspace":null}"#;
        fs::create_dir_all(document.parent().unwrap()).unwrap();
        fs::write(&document, bytes).unwrap();
        let result =
            update_locations::<()>(&data, |_| panic!("invalid locations must not be edited"));
        assert!(matches!(result, Err(LocationsError::FixedWorkspace { .. })));
        assert_eq!(fs::read(document).unwrap(), bytes);
    }
}
