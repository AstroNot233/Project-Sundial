// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::{GameLayout, ManagedFile, VersionPath};
use serde_json::{Value, json};

use super::*;

fn tree(temp: &tempfile::TempDir) -> GameDir {
    GameDir::new(
        temp.path(),
        GameLayout::Minecraft {
            launcher_cache: temp.path().into(),
        },
    )
}

fn version(game: &GameDir, name: &str, json: Value) -> PathBuf {
    let directory = game.versions().join(name);
    fs::create_dir_all(&directory).unwrap();
    fs::write(
        game.version_path(name, VersionPath::Document),
        json.to_string(),
    )
    .unwrap();
    directory
}

#[test]
fn references_and_active_operations_refuse_folder_edits() {
    let temp = tempfile::tempdir().unwrap();
    let game = tree(&temp);
    version(&game, "base", json!({"id": "base"}));
    let playing = game.lock(GameAccess::PlayVersion("base")).unwrap();
    assert!(FolderEdits::new(&game, "base").is_err());
    drop(playing);
    let installing = game.lock(GameAccess::Install).unwrap();
    assert!(FolderEdits::new(&game, "base").is_err());
    drop(installing);
    for reference in ["inheritsFrom", "jar"] {
        version(
            &game,
            "dependent",
            json!({"id": "dependent", reference: "base"}),
        );
        let edits = FolderEdits::new(&game, "base").unwrap();
        assert!(
            edits
                .rename("new")
                .unwrap_err()
                .to_string()
                .contains("dependent")
        );
        assert!(
            edits
                .remove()
                .unwrap_err()
                .to_string()
                .contains("dependent")
        );
    }
    assert!(game.versions().join("base").is_dir());
}

#[test]
fn rename_moves_native_files_and_preserves_metadata_under_the_content_lock() {
    let temp = tempfile::tempdir().unwrap();
    let game = tree(&temp);
    let directory = version(&game, "old", json!({"id": "old", "unknown": ["kept"]}));
    fs::rename(
        game.version_path("old", VersionPath::Document),
        directory.join("custom.json"),
    )
    .unwrap();
    fs::write(game.version_path("old", VersionPath::ClientJar), "jar").unwrap();
    fs::create_dir(game.version_path("old", VersionPath::LocalNatives)).unwrap();
    let edits = FolderEdits::new(&game, "old").unwrap();
    edits.configure(SettingChange::Isolation(false)).unwrap();
    let destination = edits.rename("新实例").unwrap();
    assert!(!directory.exists());
    assert!(!sidecar::read(&destination).unwrap().isolated());
    assert!(
        game.version_path("新实例", VersionPath::LocalNatives)
            .is_dir()
    );
    assert_eq!(
        fs::read(game.version_path("新实例", VersionPath::ClientJar)).unwrap(),
        b"jar"
    );
    let document = version::read_document::<Value>(&game, "新实例").unwrap();
    assert_eq!(document, json!({"id": "新实例", "unknown": ["kept"]}));
}

#[test]
fn rename_retargets_its_own_jar_and_preserves_references_to_other_versions() {
    let cases = [("old", "new"), ("base", "base")];
    #[cfg(windows)]
    let cases = cases.into_iter().chain([("OLD", "new")]);
    for (original_jar, expected_jar) in cases {
        let temp = tempfile::tempdir().unwrap();
        let game = tree(&temp);
        version(&game, "base", json!({"id": "base"}));
        version(&game, "old", json!({"id": "old", "jar": original_jar}));
        for folder in ["base", "old"] {
            fs::write(game.version_path(folder, VersionPath::ClientJar), b"jar").unwrap();
        }

        FolderEdits::new(&game, "old")
            .unwrap()
            .rename("new")
            .unwrap();

        let document = version::read_document::<Value>(&game, "new").unwrap();
        assert_eq!(document, json!({"id": "new", "jar": expected_jar}));
        let resolved = axlauncher_launch::chain::load_resolved(&game, "new").unwrap();
        assert!(
            game.version_path(resolved.jar_id(), VersionPath::ClientJar)
                .is_file()
        );
    }
}

#[test]
fn an_occupied_destination_restores_the_original_files() {
    let temp = tempfile::tempdir().unwrap();
    let game = tree(&temp);
    let original = json!({"id": "old", "unknown": "value"});
    version(&game, "old", original.clone());
    version(&game, "new", json!({"id": "new"}));
    fs::write(game.version_path("old", VersionPath::ClientJar), "jar").unwrap();
    let edits = FolderEdits::new(&game, "old").unwrap();
    assert_eq!(
        edits.rename("new").unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(
        version::read_document::<Value>(&game, "old").unwrap(),
        original
    );
    assert!(game.version_path("old", VersionPath::ClientJar).is_file());
}

#[test]
fn session_totals_accumulate_and_unknown_schemas_stay_intact() {
    let temp = tempfile::tempdir().unwrap();
    let game = tree(&temp);
    let directory = version(&game, "test", json!({"id": "test"}));
    record_playtime(&game, "test", Duration::from_secs(21)).unwrap();
    record_playtime(&game, "test", Duration::from_secs(3)).unwrap();
    let settings = sidecar::read(&directory).unwrap();
    assert_eq!(settings.playtime().total_seconds, 24);
    assert_eq!(settings.playtime().session_count, 2);
    assert!(settings.playtime().last_played_at.is_some());
    let path = ManagedFile::MinecraftInstanceSettings.path(&directory);
    let unknown = b"{\"schema_version\":2,\"isolated\":true}";
    fs::write(&path, unknown).unwrap();
    assert!(
        FolderEdits::new(&game, "test")
            .unwrap()
            .configure(SettingChange::Isolation(false))
            .is_err()
    );
    assert!(record_playtime(&game, "test", Duration::ZERO).is_err());
    assert_eq!(fs::read(path).unwrap(), unknown);
}
