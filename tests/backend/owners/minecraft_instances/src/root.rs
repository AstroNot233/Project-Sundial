// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_storage::{Directory, RunMode};
use std::fs;

#[test]
fn roots_cannot_overlap_config_cache_workspace_or_each_other() {
    let root = tempfile::tempdir().unwrap();
    let local = root.path().join("local data");
    let config = local.join("AXLauncher");
    let cache = root.path().join("machine cache");
    let workspace = root.path().join("workspace");
    let game = root.path().join("game");
    for path in [&config, &cache, &workspace, &game.join("nested")] {
        fs::create_dir_all(path).unwrap();
    }
    let data = DataDir::from_resolved_roots(
        RunMode::Installed,
        config.clone(),
        workspace.clone(),
        cache.clone(),
        root.path().join("temp"),
    )
    .unwrap();
    let registered = validate_root(&game, &data, []).unwrap();
    for candidate in [local, config, cache, workspace] {
        assert!(validate_root(&candidate, &data, []).is_err());
    }
    assert!(validate_root(&game.join("nested"), &data, [registered.as_path()]).is_err());
}

#[test]
fn unresolved_parent_components_cannot_hide_workspace_overlap() {
    let root = tempfile::tempdir().unwrap();
    let game = root.path().join("registered");
    fs::create_dir(&game).unwrap();
    let registered = canonical_game_path(&game).unwrap();
    let mut data = DataDir::isolated(root.path().join("config")).unwrap();
    let workspace = root.path().join("missing/../registered/workspace");
    data.set_directory(Directory::Workspace, Some(&workspace))
        .unwrap();
    assert!(validate_workspace(&data, true, [registered.as_path()]).is_err());
    assert!(validate_root(&game, &data, []).is_err());
}
