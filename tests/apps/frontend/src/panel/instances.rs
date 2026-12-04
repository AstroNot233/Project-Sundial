use axlauncher_core::state::profile::{self, Game};
use axlauncher_core::storage::{DataPath, Directory};

use super::*;

#[test]
fn completion_refreshes_the_list_after_reselecting_the_default_root() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().join("original");
    let worker = DataDir::isolated(&root).unwrap();
    let mut current = worker.clone();
    current
        .set_directory(Directory::AppData, Some(&fixture.path().join("other")))
        .unwrap();
    current
        .set_directory(Directory::AppData, Some(&root))
        .unwrap();
    let installed = profile::create(
        worker.path(DataPath::Profiles),
        "Installed",
        Game::new("1.21.11"),
    )
    .unwrap();
    let mut state = InstancesState::new(crate::scan_instances(Some(&current), None));
    profile::mark_installed(&installed, "1.21.11").unwrap();

    assert!(state.refresh_installed(Some(&current), &worker, &installed));
    assert_eq!(
        state
            .find(&installed)
            .unwrap()
            .profile()
            .unwrap()
            .game()
            .unwrap()
            .version_id
            .as_deref(),
        Some("1.21.11")
    );
}

#[test]
fn completion_leaves_another_instance_directory_untouched() {
    let fixture = tempfile::tempdir().unwrap();
    let worker = DataDir::isolated(fixture.path()).unwrap();
    let mut current = worker.clone();
    current
        .set_directory(Directory::Workspace, Some(&fixture.path().join("other")))
        .unwrap();
    let profiles = current.path(DataPath::Profiles);
    let selected = profile::create(profiles, "Current", Game::new("1.21.11")).unwrap();
    let mut state = InstancesState::new(crate::scan_instances(Some(&current), None));
    let installed = profile::create(
        worker.path(DataPath::Profiles),
        "Installed",
        Game::new("1.21.11"),
    )
    .unwrap();

    assert!(!state.refresh_installed(Some(&current), &worker, &installed));
    assert!(state.find(&installed).is_none());
    assert_eq!(state.selected().unwrap().location().directory(), selected);
}
