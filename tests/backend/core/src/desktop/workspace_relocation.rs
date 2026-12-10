// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::desktop::{bootstrap, events::DesktopLifecycle, java::test_runtime};
use axlauncher_storage::DataPath;
use std::fs;
use std::path::PathBuf;

struct Fixture {
    data: DataDir,
    from: PathBuf,
    to: PathBuf,
    _directory: tempfile::TempDir,
}

impl Fixture {
    fn new(action: WorkspaceAction) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let config = directory.path().join("launcher");
        let from = config.join(".axolotl");
        let to = directory.path().join("next workspace");
        let data = DataDir::from_resolved_roots(
            axlauncher_storage::RunMode::Installed,
            config.clone(),
            from.clone(),
            config.join("cache"),
            directory.path().join("tmp"),
        )
        .unwrap();
        fs::create_dir_all(from.join("profiles")).unwrap();
        update_locations(&data, |locations| {
            locations.change_workspace(WorkspaceChange::Request {
                from: from.clone(),
                to: to.clone(),
                action,
            });
            Ok(())
        })
        .unwrap();
        Self {
            data,
            from,
            to,
            _directory: directory,
        }
    }
}

#[test]
fn startup_activates_a_switch_and_keeps_both_workspaces() {
    let fixture = Fixture::new(WorkspaceAction::Switch);
    fs::create_dir_all(fixture.to.join("profiles")).unwrap();
    let mut lifecycle = DesktopLifecycle::start().unwrap();
    let startup = bootstrap::initialize(&mut lifecycle, Ok(fixture.data.clone()));
    assert!(startup.relocation.is_none());
    assert_eq!(startup.state.paths.unwrap().workspace(), fixture.to);
    assert!(fixture.from.is_dir());
    assert!(
        load_locations(&fixture.data)
            .unwrap()
            .pending_workspace()
            .is_none()
    );
}

#[test]
fn startup_defers_discovery_until_the_move_rebases_managed_java() {
    let fixture = Fixture::new(WorkspaceAction::Move);
    let component = fixture
        .data
        .path(DataPath::JavaVersions)
        .join("java-runtime-delta");
    let java = test_runtime(&component, 21);
    fs::write(
        axlauncher_storage::DirectoryDocument::RuntimeReceipt.path(&component),
        b"{}",
    )
    .unwrap();
    axlauncher_state::javas::update(&fixture.data, |catalog| catalog.add(java.clone(), 21))
        .unwrap();
    let mut lifecycle = DesktopLifecycle::start().unwrap();
    let startup = bootstrap::initialize(&mut lifecycle, Ok(fixture.data.clone()));
    assert!(startup.instances.is_empty());
    let client = startup.relocation.unwrap();
    let result = futures::executor::block_on(client.start(Arc::default())).unwrap();
    let WorkspaceRelocationResult::Completed { data, notice: None } = result else {
        panic!("workspace should complete without a notice");
    };
    let startup = bootstrap::finish_relocation(&mut lifecycle, data, None);
    assert_eq!(startup.state.paths.unwrap().workspace(), fixture.to);
    assert!(!fixture.from.exists());
    let catalog = axlauncher_state::javas::load(&fixture.data).unwrap();
    assert!(
        catalog.contains(&axlauncher_storage::rebase(&java, &fixture.from, &fixture.to).unwrap())
    );
    assert!(!catalog.contains(&java));
}

#[test]
fn a_busy_game_keeps_the_pending_move_and_the_original_workspace() {
    let fixture = Fixture::new(WorkspaceAction::Move);
    let game = axlauncher_storage::lock_workspace(
        &fixture.data,
        axlauncher_storage::WorkspaceAccess::Shared,
    )
    .unwrap();
    let marker = axlauncher_storage::GameMarker::new(&fixture.data, uuid::Uuid::new_v4());
    let _child = crate::marked_child::MarkedChild::spawn(&marker.jvm_argument());
    drop(game);
    let mut lifecycle = DesktopLifecycle::start().unwrap();
    let startup = bootstrap::initialize(&mut lifecycle, Ok(fixture.data.clone()));
    let result = futures::executor::block_on(startup.relocation.unwrap().start(Arc::default()));
    assert!(matches!(result, Err(error) if error.is_busy()));
    assert!(fixture.from.is_dir());
    assert!(!fixture.to.exists());
    assert!(
        load_locations(&fixture.data)
            .unwrap()
            .pending_workspace()
            .is_some()
    );
}

#[test]
fn cancelling_before_publication_clears_pending_and_opens_the_original_workspace() {
    let fixture = Fixture::new(WorkspaceAction::Move);
    let mut lifecycle = DesktopLifecycle::start().unwrap();
    let startup = bootstrap::initialize(&mut lifecycle, Ok(fixture.data.clone()));
    let client = startup.relocation.unwrap();
    let result =
        futures::executor::block_on(client.start(Arc::new(AtomicBool::new(true)))).unwrap();
    let WorkspaceRelocationResult::Cancelled { data } = result else {
        panic!("move should cancel");
    };
    let startup = bootstrap::finish_relocation(&mut lifecycle, data, None);
    assert_eq!(startup.state.paths.unwrap().workspace(), fixture.from);
    assert!(
        load_locations(&fixture.data)
            .unwrap()
            .pending_workspace()
            .is_none()
    );
}

#[test]
fn startup_recovers_a_published_move_before_its_locations_commit() {
    let fixture = Fixture::new(WorkspaceAction::Move);
    axlauncher_storage::relocate_tree(&fixture.from, &fixture.to, |_| {}, &AtomicBool::new(false))
        .unwrap();
    let mut lifecycle = DesktopLifecycle::start().unwrap();
    let startup = bootstrap::initialize(&mut lifecycle, Ok(fixture.data.clone()));
    let client = startup.relocation.unwrap();
    let result = futures::executor::block_on(client.start(Arc::default())).unwrap();
    assert!(matches!(
        result,
        WorkspaceRelocationResult::Completed { notice: None, .. }
    ));
    let locations = load_locations(&fixture.data).unwrap();
    assert_eq!(locations.workspace(), Some(fixture.to.as_path()));
    assert!(locations.pending_workspace().is_none());
    assert!(!fixture.from.exists());
}

#[test]
fn startup_retries_cleanup_after_the_destination_becomes_active() {
    let fixture = Fixture::new(WorkspaceAction::Move);
    axlauncher_storage::relocate_tree(&fixture.from, &fixture.to, |_| {}, &AtomicBool::new(false))
        .unwrap();
    update_locations(&fixture.data, |locations| {
        assert!(locations.change_workspace(WorkspaceChange::Published));
        Ok(())
    })
    .unwrap();

    let mut lifecycle = DesktopLifecycle::start().unwrap();
    let startup = bootstrap::initialize(&mut lifecycle, Ok(fixture.data.clone()));
    let client = startup.relocation.unwrap();
    assert!(client.is_cleanup());
    let result = futures::executor::block_on(client.start(Arc::default())).unwrap();
    let WorkspaceRelocationResult::Completed { data, notice: None } = result else {
        panic!("cleanup should complete without a notice");
    };
    assert_eq!(data.path(DataPath::Workspace), fixture.to);
    let locations = load_locations(&data).unwrap();
    assert_eq!(locations.workspace(), Some(fixture.to.as_path()));
    assert!(locations.pending_workspace().is_none());
    assert!(!axlauncher_storage::workspace_move_published(&fixture.from, &fixture.to).unwrap());
}
