// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn failed_native_repairs_settle_the_registered_root_slot() {
    use crate::installations::Installation;
    use axlauncher_core::desktop::installation::{InstallState, InstallTarget};
    use axlauncher_core::storage::{GameAccess, GameDir, GameLayout, VersionPath};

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
    let view = desktop(&cx, data.clone(), lifecycle.events());
    let key = cx.update(|cx| {
        view.update(cx, |view, cx| {
            let key = view
                .instances
                .find(directory)
                .and_then(InstallTarget::for_instance)
                .unwrap()
                .key();
            view.repair_instance(directory, cx);
            assert!(matches!(
                &view.installations[tree.root()][&key],
                Installation::Running(InstallState::Preparing)
            ));
            key
        })
    });
    wait_for_failed_repair(&cx, &view, tree.root(), &key);
    cx.read(|cx| assert!(!view.read(cx).installations.contains_key(data.game().root())));
    cx.quit();
}

fn wait_for_failed_repair(cx: &TestAppContext, view: &Entity<RootView>, root: &Path, key: &str) {
    use crate::installations::Installation;

    let deadline = std::time::Instant::now() + DEADLINE;
    loop {
        cx.run_until_parked();
        let settled = cx.read(|cx| {
            matches!(
                view.read(cx).installations[root][key],
                Installation::Failed(_)
            )
        });
        if settled {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "native repair did not settle its slot"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
