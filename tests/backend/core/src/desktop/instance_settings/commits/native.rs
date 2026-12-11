// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use futures::executor::block_on;
use std::sync::Arc;

#[test]
fn unlinking_a_native_pack_allows_shared_isolation_without_touching_content() {
    use crate::desktop::instance_discovery::discover_root;
    use crate::desktop::instance_model::InstanceRoot;

    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let (root, game) = register_minecraft(&data, temp.path(), &lifecycle);
    write_version(&game, "Pack", r#"{"id":"Pack"}"#);
    let directory = game.versions().join("Pack");
    let settings = axlauncher_storage::ManagedFile::MinecraftInstanceSettings.path(&directory);
    let lock = axlauncher_storage::ManagedFile::MinecraftPackLock.path(&directory);
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(&settings, r#"{"schema_version":1,"pack":{"project":"modrinth:pack","version":"modrinth:version","version_label":"1","file_name":"pack.mrpack","archive_sha1":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","options":[]}}"#).unwrap();
    std::fs::write(&lock, r#"{"files":{}}"#).unwrap();
    let content = directory.join("options.txt");
    std::fs::write(&content, b"keep").unwrap();
    let registered = InstanceRoot::Minecraft(root);
    let entry = discover_root(&data, &registered).instances.remove(0);
    let target = Arc::new(InstanceTarget::from_instance(&entry, &data).unwrap());
    let events = lifecycle.events();
    let (sender, updates) = mpsc::channel();
    let _observation = events
        .register(
            registered.scope(&data.clone().into(), &events),
            Registration::post_hook(
                CallbackOptions::new("minecraft-unlink-test", 0, DEADLINE),
                Commits(sender),
            ),
        )
        .unwrap();
    assert!(matches!(
        block_on(submit_isolation(
            target.clone(),
            data.clone().into(),
            events.clone(),
            false
        )),
        Err(crate::desktop::instances::InstanceCommandError::Linked)
    ));
    block_on(submit_unlink_pack(
        target.clone(),
        data.clone().into(),
        events.clone(),
    ))
    .unwrap();
    let (_, commit) = updates.recv_timeout(DEADLINE).unwrap();
    assert_eq!(commit.change(), InstanceChange::PackUnlinked);
    assert!(
        discover_root(&data, &registered).instances[0]
            .pack_link()
            .is_none()
    );
    assert!(!lock.exists());
    assert_eq!(std::fs::read(content).unwrap(), b"keep");
    block_on(submit_isolation(target, data.into(), events, false)).unwrap();
}

#[test]
fn minecraft_rename_observes_the_destination_key_and_moves_the_java_choice() {
    use crate::desktop::instance_discovery::discover_root;
    use crate::desktop::instance_model::InstanceRoot;

    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let (root, game) = register_minecraft(&data, temp.path(), &lifecycle);
    write_version(&game, "Original", r#"{"id":"Original"}"#);
    let saved_root = &data;
    let java_path = temp.path().join("java");
    state::javas::update(saved_root, |saved| {
        saved.set_minecraft_preference(root.id(), "Original", Some(java_path.clone()))
    })
    .unwrap();
    let registered = InstanceRoot::Minecraft(root.clone());
    let entry = discover_root(&data, &registered).instances.remove(0);
    let target = InstanceTarget::from_instance(&entry, &data).unwrap();
    let events = lifecycle.events();
    let (sender, updates) = mpsc::channel();
    let _observation = events
        .register(
            registered.scope(&data.clone().into(), &events),
            Registration::post_hook(
                CallbackOptions::new("minecraft-rename-test", 0, DEADLINE),
                Commits(sender),
            ),
        )
        .unwrap();
    target.check_scope(&data).unwrap();
    let renamed = target
        .native
        .as_ref()
        .unwrap()
        .rename(&data, &events, "New name", &EditCancellation::default())
        .unwrap();
    let (_, commit) = updates.recv_timeout(DEADLINE).unwrap();
    let entry = discover_root(&data, &registered).instances.remove(0);
    assert_eq!(renamed, entry.location().directory());
    assert_eq!(commit.instance(), Some(entry.id()));
    let java = state::javas::load(saved_root).unwrap();
    assert_eq!(java.minecraft_preference(root.id(), "Original"), None);
    assert_eq!(
        java.minecraft_preference(root.id(), "New name"),
        Some(java_path.as_path())
    );
}

#[test]
fn minecraft_deletion_clears_only_the_removed_folders_java_choice() {
    use crate::desktop::instance_discovery::discover_root;
    use crate::desktop::instance_model::InstanceRoot;

    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let (root, game) = register_minecraft(&data, temp.path(), &lifecycle);
    for (name, json) in [
        ("base", r#"{"id":"base"}"#),
        ("dependent", r#"{"id":"dependent","inheritsFrom":"base"}"#),
    ] {
        write_version(&game, name, json);
    }
    let java_path = temp.path().join("java");
    let data_root = &data;
    state::javas::update(data_root, |saved| {
        for folder in ["base", "dependent"] {
            saved.set_minecraft_preference(root.id(), folder, Some(java_path.clone()));
        }
    })
    .unwrap();
    let entry = discover_root(&data, &InstanceRoot::Minecraft(root.clone()))
        .instances
        .remove(0);
    let target = InstanceTarget::from_instance(&entry, &data).unwrap();
    let events = lifecycle.events();
    assert!(
        target
            .delete(&data, &events)
            .unwrap_err()
            .contains("references")
    );
    assert_eq!(
        state::javas::load(data_root)
            .unwrap()
            .minecraft_preference(root.id(), "base"),
        Some(java_path.as_path())
    );

    write_version(&game, "dependent", r#"{"id":"dependent"}"#);
    target.delete(&data, &events).unwrap();
    assert!(!entry.location().directory().exists());
    let saved = state::javas::load(data_root).unwrap();
    assert_eq!(saved.minecraft_preference(root.id(), "base"), None);
    assert_eq!(
        saved.minecraft_preference(root.id(), "dependent"),
        Some(java_path.as_path())
    );
}

#[test]
fn minecraft_java_writes_refuse_a_folder_edit_and_a_deleted_instance() {
    use crate::desktop::instance_discovery::discover_root;
    use crate::desktop::instance_model::InstanceRoot;
    use axlauncher_storage::GameAccess;

    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let (root, game) = register_minecraft(&data, temp.path(), &lifecycle);
    write_version(&game, "Original", r#"{"id":"Original"}"#);
    let entry = discover_root(&data, &InstanceRoot::Minecraft(root))
        .instances
        .remove(0);
    let runtime = java::test_runtime(&temp.path().join("test-java"), 21);
    let runtime = java::add(&data, &runtime).unwrap();
    let select = || java::set_minecraft_preference(&data, &events, &entry, Some(runtime.path()));

    let edits = game.lock(GameAccess::EditVersion("Original")).unwrap();
    assert!(matches!(
        select(),
        Err(java::JavaCatalogError::InstanceLock(_))
    ));
    assert_eq!(java::list(&data).unwrap().instance_preference(&entry), None);
    drop(edits);
    select().unwrap();
    assert_eq!(
        java::list(&data).unwrap().instance_preference(&entry),
        Some(runtime.path())
    );

    InstanceTarget::from_instance(&entry, &data)
        .unwrap()
        .delete(&data, &events)
        .unwrap();
    assert!(matches!(
        select(),
        Err(java::JavaCatalogError::InstanceChanged)
    ));
    assert_eq!(java::list(&data).unwrap().instance_preference(&entry), None);
}

fn register_minecraft(
    data: &DataDir,
    parent: &Path,
    lifecycle: &DesktopLifecycle,
) -> (axlauncher_state::MinecraftRoot, axlauncher_storage::GameDir) {
    use crate::desktop::{bootstrap::load_startup_with_events, settings::SettingsRequest};
    use axlauncher_storage::{GameDir, GameLayout};

    let directory = parent.join("minecraft");
    std::fs::create_dir(&directory).unwrap();
    let (_, client) = load_startup_with_events(data.clone(), &lifecycle.events());
    let committed = futures::executor::block_on(
        client
            .unwrap()
            .submit(SettingsRequest::AddMinecraftRoot(directory)),
    )
    .unwrap()
    .unwrap();
    let settings = committed.payload().snapshot();
    let root = settings.minecraft_roots().next().unwrap().clone();
    let tree = GameDir::new(
        root.path(),
        GameLayout::Minecraft {
            launcher_cache: data.path(DataPath::Cache).to_owned(),
        },
    );
    (root, tree)
}

fn write_version(game: &axlauncher_storage::GameDir, name: &str, json: &str) {
    let document = game.version_path(name, axlauncher_storage::VersionPath::Document);
    std::fs::create_dir_all(document.parent().unwrap()).unwrap();
    std::fs::write(document, json).unwrap();
}
