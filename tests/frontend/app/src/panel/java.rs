// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{Activity, JavaPanel, Operation, catalog_rows};
use axlauncher_core::desktop::events::DesktopLifecycle;
use axlauncher_storage::{DataDir, DataPath};

trait RunOperation {
    fn run(
        self,
        data: &DataDir,
        events: &axlauncher_core::desktop::events::DesktopEvents,
    ) -> Result<super::JavaCatalog, super::OperationError>;
}

impl RunOperation for Operation {
    fn run(
        self,
        data: &DataDir,
        events: &axlauncher_core::desktop::events::DesktopEvents,
    ) -> Result<super::JavaCatalog, super::OperationError> {
        futures::executor::block_on(axlauncher_core::desktop::java::submit(
            data.clone(),
            events,
            self,
        ))
    }
}

#[test]
fn returning_to_a_data_root_does_not_reuse_its_in_flight_result() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    let left = DataDir::isolated(left.path()).unwrap();
    let right = DataDir::isolated(right.path()).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let mut panel = JavaPanel::idle(None, lifecycle.events());
    panel.change_paths(Some(left.clone().into()));
    panel
        .begin(Activity::SavingProfile("profile".into()))
        .unwrap();
    assert!(panel.active().is_some());

    panel.change_paths(Some(right.clone().into()));
    assert!(!panel.write_pending("profile"));
    panel.begin(Activity::Loading).unwrap();
    assert!(panel.take_completed(right.identity()).is_some());

    panel.change_paths(Some(left.clone().into()));
    assert!(panel.busy());
    assert!(panel.active().is_none());
    assert!(panel.write_pending("profile"));
    assert!(!panel.write_pending("another-profile"));
    assert!(panel.take_completed(left.identity()).is_none());
    assert!(!panel.busy());
}

#[test]
fn java_panel_actions_reopen_saved_catalog_and_instance_choices() {
    let folder = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(folder.path()).unwrap();
    let executable = java_fixture(folder.path());
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let registered = Operation::Add(executable).run(&data, &events).unwrap();
    let path = registered.paths().next().unwrap().to_owned();
    assert_eq!(catalog_rows(&registered)[path.as_path()].preferred, [42]);
    let profile = "selected-instance".to_owned();

    Operation::Select {
        profile: profile.clone(),
        path: Some(path.clone()),
    }
    .run(&data, &events)
    .unwrap();
    let loaded = Operation::Refresh.run(&data, &events).unwrap();
    assert_eq!(
        loaded.preferred().collect::<Vec<_>>(),
        [(42, path.as_path())]
    );
    assert_eq!(loaded.profile_runtime(&profile).unwrap().major(), 42);
    let other = "another-instance".to_owned();
    assert!(loaded.profile_preference(&other).is_none());
    let both = Operation::Select {
        profile: other.clone(),
        path: Some(path.clone()),
    }
    .run(&data, &events)
    .unwrap();
    assert_eq!(both.profile_preference(&other), Some(path.as_path()));

    let automatic = Operation::Select {
        profile: profile.clone(),
        path: None,
    }
    .run(&data, &events)
    .unwrap();
    assert!(automatic.profile_preference(&profile).is_none());
    assert_eq!(automatic.profile_preference(&other), Some(path.as_path()));
    let removed = Operation::Remove(path).run(&data, &events).unwrap();
    assert!(removed.paths().next().is_none());
    assert!(removed.preferred().next().is_none());
}

fn java_fixture(root: &std::path::Path) -> std::path::PathBuf {
    let home = root.join("jdk");
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(home.join("release"), b"JAVA_VERSION=\"42.0.1\"\n").unwrap();
    let executable = bin.join(if cfg!(windows) { "java.exe" } else { "java" });
    std::fs::write(&executable, b"java fixture").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    executable
}

#[test]
fn java_panel_saves_a_preference_for_only_the_selected_native_root() {
    use axlauncher_core::desktop::instance_discovery::discover_root;
    use axlauncher_core::desktop::instance_model::InstanceRoot;
    use axlauncher_core::desktop::{
        bootstrap::load_startup_with_events, settings::SettingsRequest,
    };
    use axlauncher_storage::{GameDir, GameLayout, VersionPath};

    let fixture = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(fixture.path().join("launcher")).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let catalog = Operation::Add(java_fixture(fixture.path()))
        .run(&data, &events)
        .unwrap();
    let java = catalog.paths().next().unwrap().to_owned();
    let make_instance = |name| {
        let path = fixture.path().join(name);
        std::fs::create_dir(&path).unwrap();
        let (_, client) = load_startup_with_events(data.clone(), &lifecycle.events());
        let committed = futures::executor::block_on(
            client
                .unwrap()
                .submit(SettingsRequest::AddMinecraftRoot(path)),
        )
        .unwrap()
        .unwrap();
        let settings = committed.payload().snapshot();
        let root = settings
            .minecraft_roots()
            .find(|root| root.path().ends_with(name))
            .unwrap();
        let game = GameDir::new(
            root.path(),
            GameLayout::Minecraft {
                launcher_cache: data.path(DataPath::Cache).to_owned(),
            },
        );
        let version = game.version_path("Same folder", VersionPath::Document);
        std::fs::create_dir_all(version.parent().unwrap()).unwrap();
        std::fs::write(version, br#"{"id":"Same folder"}"#).unwrap();
        discover_root(&data, &InstanceRoot::Minecraft(root.clone()))
            .instances
            .remove(0)
    };
    let preferred = make_instance("left");
    let other = make_instance("right");
    let catalog = Operation::SelectMinecraft {
        instance: Box::new(preferred.clone()),
        path: Some(java.clone()),
    }
    .run(&data, &events)
    .unwrap();
    assert_eq!(
        catalog.instance_preference(&preferred),
        Some(java.as_path())
    );
    assert_eq!(catalog.instance_preference(&other), None);
}
