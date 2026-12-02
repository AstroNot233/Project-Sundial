// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn a_pathless_artifact_uses_its_maven_coordinate_and_keeps_its_metadata() {
    let root = tempfile::tempdir().unwrap();
    let game = GameDir::new(
        root.path(),
        GameLayout::Minecraft {
            launcher_cache: root.path().join("cache"),
        },
    );
    let library: Library = serde_json::from_value(serde_json::json!({
        "name": "org.example:wrapper:1.0",
        "downloads": {"artifact": {"url": "https://example.invalid/wrapper.jar", "sha1": ABC_SHA1, "size": ABC.len()}}
    }))
    .unwrap();
    let libraries = [library];
    let missing = missing_libraries(&game, &libraries, &target());
    let relative = "org/example/wrapper/1.0/wrapper-1.0.jar";
    let path = game.libraries().join(relative);
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].path, path);
    assert_eq!(missing[0].url, "https://example.invalid/wrapper.jar");
    assert_eq!(missing[0].sha1.as_deref(), Some(ABC_SHA1));
    assert_eq!(missing[0].size, Some(ABC.len() as u64));
    assert_eq!(
        axlauncher_launch::classpath::first_missing_library(
            game.libraries(),
            &libraries,
            &target()
        ),
        Some(path)
    );
    write_file(game.libraries(), relative, ABC);
    assert!(missing_libraries(&game, &libraries, &target()).is_empty());
}

#[test]
fn a_legacy_native_requires_the_classifier_without_the_empty_jar() {
    let root = tempfile::tempdir().unwrap();
    let game = GameDir::new(
        root.path(),
        GameLayout::Minecraft {
            launcher_cache: root.path().join("cache"),
        },
    );
    let library: Library = serde_json::from_value(serde_json::json!({
        "name": "org.example:platform:1.0",
        "natives": {"windows": "natives-windows"},
        "downloads": {
            "artifact": {"path": "org/example/empty.jar", "sha1": "b04f3ee8f5e43fa3b162981b50bb72fe1acabb33", "size": 22},
            "classifiers": {"natives-windows": {"sha1": ABC_SHA1, "size": ABC.len()}}
        }
    }))
    .unwrap();
    let libraries = [library];
    let relative = "org/example/platform/1.0/platform-1.0-natives-windows.jar";
    let missing = missing_libraries(&game, &libraries, &target());
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].path, game.libraries().join(relative));
    write_file(game.libraries(), relative, ABC);
    assert!(missing_library_files(&game, &libraries, &target(), true).is_empty());
    assert_eq!(
        axlauncher_launch::classpath::first_missing_library(
            game.libraries(),
            &libraries,
            &target()
        ),
        None
    );
}
