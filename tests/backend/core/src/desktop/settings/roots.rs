// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn root_commands_reject_the_managed_workspace_and_preserve_external_roots() {
    let fixture = fixture();
    let conflicting = fixture.data.path(DataPath::Workspace).join("minecraft");
    std::fs::create_dir_all(&conflicting).unwrap();
    let add_conflicting_root = fixture
        .service
        .submit(SettingsRequest::AddMinecraftRoot(conflicting));
    assert!(reply(add_conflicting_root).is_err());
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

    let candidate = fixture.data.path(DataPath::Root).join("external-minecraft");
    std::fs::create_dir_all(&candidate).unwrap();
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
