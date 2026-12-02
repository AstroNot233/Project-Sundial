// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;

use axlauncher_storage::VersionPath;

use super::*;
use crate::desktop::installation::registrations::RootSettings;
use crate::desktop::instance_model::{InstanceRoot, discover_root};

#[test]
fn native_pack_publishes_overrides_and_game_files_together_or_drops_the_stage() {
    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
    let directory = temp.path().join("minecraft");
    fs::create_dir(&directory).unwrap();
    let settings = RootSettings::new(&data).register(&directory).unwrap();
    let root = settings.minecraft_roots().next().unwrap();
    let registered = InstanceRoot::Minecraft(root.clone());
    for (name, valid) in [("Complete pack", true), ("Failed pack", false)] {
        let pack = StagedMinecraftPack::new(
            &data,
            root,
            name,
            MinecraftPackSource {
                provider: "Modrinth".into(),
                project_id: None,
                version_id: "1".into(),
                file_name: None,
            },
        )
        .unwrap();
        assert!(
            pack.check_pack_path(&format!("{name}.jar/foreign"))
                .is_err()
        );
        assert!(pack.check_pack_path(&format!("{name}.JSON")).is_err());
        let mods = ManagedFile::InstanceMods.path(pack.directory());
        fs::create_dir(&mods).unwrap();
        fs::write(mods.join("bundled.jar"), b"bundled").unwrap();
        let stage = pack.target.stage.staging().to_owned();
        let tree = pack.target.tree.clone();
        if valid {
            fs::write(
                ManagedFile::MinecraftStagedClient(name).path(&stage),
                b"client",
            )
            .unwrap();
            fs::write(
                ManagedFile::MinecraftVanillaInput.path(&stage),
                br#"{"id":"1.20.1"}"#,
            )
            .unwrap();
        }
        let _guard = pack.target.lock(&data).unwrap();
        let result = pack
            .target
            .publish(&data, "1.20.1", false, &InstallCancellation::default());
        if valid {
            assert_published(&data, &registered, &tree, name, result.unwrap());
        } else {
            assert!(result.is_err());
            assert!(!tree.versions().join(name).exists());
        }
        assert!(!stage.exists());
    }
}

fn assert_published(
    data: &DataDir,
    root: &InstanceRoot,
    tree: &GameDir,
    name: &str,
    published: PathBuf,
) {
    assert_eq!(published, tree.versions().join(name));
    assert_eq!(
        fs::read(
            ManagedFile::InstanceMods
                .path(&published)
                .join("bundled.jar")
        )
        .unwrap(),
        b"bundled"
    );
    assert!(tree.version_path(name, VersionPath::Document).is_file());
    let instance = discover_root(data, root).instances.remove(0);
    assert_eq!(instance.location().working_directory(), published);
    assert!(instance.content_instance().unwrap().is_modpack());
}
