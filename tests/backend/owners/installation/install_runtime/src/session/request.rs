// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::{DataDir, DataPath, GameAccess, GameDir, GameLayout, RunMode};

use super::*;

fn command(version: &str) -> Command {
    Command::new(
        Target::new(version.into(), None),
        MirrorSettings::default(),
        DnsResolution::System,
        1,
        JavaPaths::new(Vec::new(), Vec::new()),
    )
}

#[test]
fn a_minecraft_install_runs_under_the_callers_tree_lock() {
    use axlauncher_storage::MinecraftStaging;

    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path()).unwrap();
    let game = GameDir::new(
        temp.path(),
        GameLayout::Minecraft {
            launcher_cache: data.path(DataPath::Cache).to_path_buf(),
        },
    );
    let guard: Arc<[fs::File]> = Arc::from([game.lock(GameAccess::Install).unwrap()]);
    let stage = MinecraftStaging::new(game.root(), "name").unwrap();
    let staged = MinecraftInstall::staged(&game, "name".into(), stage.path().to_owned());
    assert_eq!(staged.tree(&data), game);
    assert_eq!(staged.staging(), Some(stage.path()));
    let mut unlocked = command("1.20.1");
    unlocked.minecraft = Some(staged);
    assert!(unlocked.lock(&data).is_err());
    let staged = MinecraftInstall::staged(&game, "name".into(), stage.path().to_owned());
    let mut locked = command("1.20.1").with_minecraft(staged, guard);
    assert_eq!(locked.lock(&data).unwrap().len(), 1);
}

#[test]
fn the_install_lock_preserves_workspace_access_after_the_caller_drops_it() {
    use axlauncher_storage::{WorkspaceAccess, lock_workspace};

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let data = DataDir::from_resolved_roots(
        RunMode::Installed,
        root.to_owned(),
        root.join(".axolotl"),
        root.join("cache"),
        root.join("scratch"),
    )
    .unwrap();
    assert!(command("1.21.11").lock(&data).is_err());
    let workspace = lock_workspace(&data, WorkspaceAccess::Shared).unwrap();
    let held = command("1.21.11")
        .with_workspace_lock(Some(&workspace))
        .unwrap()
        .lock(&data)
        .unwrap();
    drop(workspace);
    assert!(lock_workspace(&data, WorkspaceAccess::Relocate).is_err());
    drop(held);
    assert!(lock_workspace(&data, WorkspaceAccess::Relocate).is_ok());
}

#[test]
fn a_java_only_install_can_run_while_shared_game_files_are_locked_for_launch() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let game_lock = data.game().lock(GameAccess::Launch).unwrap();
    let mut java = command("fabric-loader-1.21.11").with_required_java(21);
    assert!(java.lock(&data).unwrap().is_empty());
    drop(game_lock);
}
