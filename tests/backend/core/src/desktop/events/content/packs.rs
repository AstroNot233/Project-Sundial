// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

const PACKS: [(&str, ResourceKind, bool); 5] = [
    ("datapacks/global.zip", ResourceKind::DataPack, true),
    (
        "resourcepacks/textures.zip",
        ResourceKind::ResourcePack,
        true,
    ),
    (
        "saves/First/datapacks/shared.zip",
        ResourceKind::DataPack,
        true,
    ),
    (
        "saves/Second/datapacks/shared.zip",
        ResourceKind::DataPack,
        true,
    ),
    (
        "shaderpacks/lighting.zip.disabled",
        ResourceKind::ShaderPack,
        false,
    ),
];

#[test]
fn the_content_list_keeps_pack_paths_and_hashes_after_refresh() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instance = fixture(&data);
    for (relative, _, _) in PACKS {
        let path = instance.directory().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"abc").unwrap();
    }
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let content = crate::desktop::bootstrap::content_client(&events).bind(data);
    let (_terminal, terminal) = terminals(&events);
    content.refresh(&instance, RefreshMode::Normal).unwrap();
    assert!(matches!(
        terminal.recv_timeout(DEADLINE).unwrap().outcome,
        RefreshOutcome::Completed(_)
    ));
    let listed = runtime()
        .unwrap()
        .block_on(content.list(&instance))
        .unwrap();
    assert_eq!(listed.refresh, None);
    assert_eq!(listed.entries.len(), PACKS.len() + 1);
    for (relative, kind, enabled) in PACKS {
        let entry = listed
            .entries
            .iter()
            .find(|entry| entry.relative_path == relative)
            .unwrap();
        assert_eq!(entry.kind(), kind);
        assert_eq!(entry.enabled, enabled);
        assert_eq!(entry.update, UpdateState::NotApplicable);
        assert_eq!(
            entry.sha1.as_ref().unwrap().as_str(),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        let revealed = content.entry_path(&instance, relative).unwrap();
        let expected = instance.directory().join(relative);
        assert_eq!(
            revealed.canonicalize().unwrap(),
            expected.canonicalize().unwrap()
        );
    }
}
