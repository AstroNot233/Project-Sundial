// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::{DataPath, canonical_game_path};

use super::*;
use crate::desktop::settings::WorkspaceAction;

#[test]
fn root_commands_validate_against_the_latest_committed_workspace() {
    let fixture = fixture();
    let workspace = fixture._root.path().join("new workspace");
    let candidate = workspace.join("minecraft");
    std::fs::create_dir_all(workspace.join("profiles")).unwrap();
    std::fs::create_dir(&candidate).unwrap();
    let set_workspace = fixture
        .service
        .submit(SettingsRequest::Workspace(Some(workspace.clone())));
    let add_conflicting_root = fixture
        .service
        .submit(SettingsRequest::AddMinecraftRoot(candidate.clone()));
    let commit = reply(set_workspace).unwrap().unwrap();
    assert_eq!(
        commit.payload().paths().workspace(),
        fixture.data.path(DataPath::Workspace)
    );
    let pending = commit.payload().snapshot().pending_workspace().unwrap();
    assert_eq!(pending.from(), fixture.data.path(DataPath::Workspace));
    assert_eq!(pending.to(), canonical_game_path(&workspace).unwrap());
    assert_eq!(pending.action(), WorkspaceAction::Switch);
    let error = reply(add_conflicting_root).unwrap_err();
    assert!(error.to_string().contains("Overlaps"));
    let terminal = fixture.settled.recv_timeout(DEADLINE).unwrap();
    assert_eq!(
        terminal.metadata().state_version,
        commit.metadata().state_version
    );
    let failure = fixture.settled.recv_timeout(DEADLINE).unwrap();
    assert_eq!(failure.payload().outcome(), SettingsOutcome::Failed);
    assert_eq!(failure.metadata().state_version, None);
    assert_eq!(
        SettingsClient::load(&fixture.data)
            .unwrap()
            .minecraft_roots()
            .len(),
        0
    );

    reply(
        fixture
            .service
            .submit(SettingsRequest::CancelWorkspaceChange),
    )
    .unwrap();
    let added = reply(
        fixture
            .service
            .submit(SettingsRequest::AddMinecraftRoot(candidate.clone())),
    )
    .unwrap()
    .unwrap();
    let root = added.payload().snapshot().minecraft_roots().next().unwrap();
    let removed = reply(
        fixture
            .service
            .submit(SettingsRequest::RemoveMinecraftRoot(root.id())),
    )
    .unwrap()
    .unwrap();
    assert_eq!(removed.payload().snapshot().minecraft_roots().len(), 0);
    assert!(candidate.is_dir());
}

#[test]
fn a_workspace_with_profiles_is_recorded_as_a_switch_and_can_be_overwritten() {
    let fixture = fixture();
    let first = fixture._root.path().join("first workspace");
    let second = fixture._root.path().join("second workspace");
    std::fs::create_dir_all(first.join("profiles")).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    let switched = reply(
        fixture
            .service
            .submit(SettingsRequest::Workspace(Some(first.clone()))),
    )
    .unwrap()
    .unwrap();
    let pending = switched.payload().snapshot().pending_workspace().unwrap();
    assert_eq!(pending.action(), WorkspaceAction::Switch);
    assert_eq!(pending.to(), canonical_game_path(&first).unwrap());
    assert_eq!(switched.payload().snapshot().workspace(), None);

    let overwritten = reply(
        fixture
            .service
            .submit(SettingsRequest::Workspace(Some(second.clone()))),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        overwritten
            .payload()
            .snapshot()
            .pending_workspace()
            .unwrap()
            .to(),
        canonical_game_path(&second).unwrap()
    );
}

#[test]
fn a_nonempty_folder_without_workspace_markers_is_rejected() {
    let fixture = fixture();
    let target = fixture._root.path().join("unrelated");
    std::fs::create_dir(&target).unwrap();
    std::fs::write(target.join("notes.txt"), b"keep").unwrap();
    let error = reply(
        fixture
            .service
            .submit(SettingsRequest::Workspace(Some(target))),
    )
    .unwrap_err();
    assert!(error.to_string().contains("workspace"));
}

#[test]
fn an_unavailable_workspace_allows_preferences_and_switching_to_an_existing_workspace() {
    let fixture = fixture();
    let offline = fixture._root.path().join("offline");
    let replacement = fixture._root.path().join("replacement");
    std::fs::create_dir_all(replacement.join("profiles")).unwrap();
    axlauncher_state::locations::update_locations(&fixture.data, |locations| {
        locations.set_workspace(Some(offline.clone()));
        Ok(())
    })
    .unwrap();
    reply(
        fixture
            .service
            .submit(SettingsRequest::Theme(ThemeChoice::Light)),
    )
    .unwrap();
    let committed = reply(
        fixture
            .service
            .submit(SettingsRequest::Workspace(Some(replacement.clone()))),
    )
    .unwrap()
    .unwrap();
    let pending = committed.payload().snapshot().pending_workspace().unwrap();
    assert_eq!(pending.from(), offline);
    assert_eq!(pending.to(), canonical_game_path(&replacement).unwrap());
    assert_eq!(pending.action(), WorkspaceAction::Switch);
    assert!(!offline.exists());
}
