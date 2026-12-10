// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn an_unavailable_game_tree_releases_the_launch_after_failure() {
    use crate::launches::Launch;
    use axlauncher_storage::{GameAccess, GameDir, GameLayout, VersionPath};

    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
    let root = temp.path().join("native");
    std::fs::create_dir(&root).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let settings = register_minecraft(&data, &lifecycle.events(), root);
    let tree = GameDir::new(
        settings.minecraft_roots().next().unwrap().path(),
        GameLayout::Minecraft {
            launcher_cache: data.path(DataPath::Cache).to_owned(),
        },
    );
    let document = tree.version_path("fixture", VersionPath::Document);
    let directory = document.parent().unwrap();
    std::fs::create_dir_all(directory).unwrap();
    std::fs::write(&document, br#"{"id":"fixture","clientVersion":"1.21.11"}"#).unwrap();
    let _lock = tree.lock(GameAccess::Install).unwrap();
    let cx = TestAppContext::single();
    let (window, view) = desktop_window(&cx, data, lifecycle.events());
    let pending_until = Instant::now() + DEADLINE;
    while cx.read(|cx| view.read(cx).accounts.read(cx).account_selection_pending()) {
        assert!(
            Instant::now() < pending_until,
            "account selection did not settle"
        );
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(10));
    }
    VisualTestContext::from_window(window, &cx).update(|window, cx| {
        view.update(cx, |view, cx| view.launch(directory, window, cx));
    });
    cx.read(|cx| assert!(view.read(cx).launches.contains_key(directory)));
    let deadline = Instant::now() + DEADLINE;
    loop {
        cx.run_until_parked();
        let settled = cx.read(|cx| {
            matches!(
                view.read(cx).launches.get(directory),
                Some((_, Launch::Failed(_)))
            )
        });
        if settled {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the blocked launch did not settle"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    cx.read(|cx| assert!(!view.read(cx).instance_files_busy(directory)));
    cx.quit();
}
