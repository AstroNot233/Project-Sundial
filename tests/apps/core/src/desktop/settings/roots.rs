// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn root_commands_validate_against_the_latest_committed_workspace() {
    let fixture = fixture();
    let workspace = fixture.data.path(DataPath::Root).join("new workspace");
    let candidate = workspace.join("minecraft");
    std::fs::create_dir_all(&candidate).unwrap();
    let set_workspace = fixture
        .service
        .submit(SettingsRequest::Workspace(Some(workspace.clone())));
    let add_conflicting_root = fixture
        .service
        .submit(SettingsRequest::AddMinecraftRoot(candidate.clone()));
    let commit = reply(set_workspace).unwrap().unwrap();
    assert_eq!(
        commit.payload().paths().path(DataPath::Workspace),
        workspace
    );
    assert!(reply(add_conflicting_root).is_err());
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

    reply(fixture.service.submit(SettingsRequest::Workspace(None))).unwrap();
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
