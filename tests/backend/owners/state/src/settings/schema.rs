// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn the_launcher_language_defaults_and_persists_independently_of_minecraft() {
    let temp = TempRoot::new();
    let paths = DataDir::isolated(temp.path()).unwrap();
    let root = &paths;
    let path = seed(
        root,
        r#"{"schema_version":1,"data":{"default_game_language":"ja_jp"}}"#,
    );
    assert_eq!(
        load_settings(root).unwrap().data.launcher_language(),
        LauncherLanguage::English
    );

    update_settings(root, |data| {
        data.apply_change(SettingsChange::LauncherLanguage(
            LauncherLanguage::SimplifiedChinese,
        ));
    })
    .unwrap();

    let data = load_settings(root).unwrap().data;
    assert_eq!(
        data.launcher_language(),
        LauncherLanguage::SimplifiedChinese
    );
    assert_eq!(data.default_game_language(), "ja_jp");
    let document: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(document["data"]["launcher_language"], "zh-CN");
}

#[test]
fn an_unrecognized_launcher_language_survives_unrelated_updates() {
    for invalid in [r#""fr-FR""#, "null", "42", r#"{"language": "fr-FR"}"#] {
        let temp = TempRoot::new();
        let paths = DataDir::isolated(temp.path()).unwrap();
        let root = &paths;
        seed(
            root,
            &format!(
                r#"{{"schema_version":1,"data":{{"launcher_language":{invalid},"theme":"light","default_game_language":"ja_jp"}}}}"#
            ),
        );

        let loaded = load_settings(root).unwrap();
        assert_eq!(loaded.origin, SettingsOrigin::Stored);
        assert_eq!(loaded.data.launcher_language(), LauncherLanguage::English);
        assert_eq!(loaded.data.theme(), ThemeChoice::Light);
        assert_eq!(loaded.data.default_game_language(), "ja_jp");

        let saved = update_settings(root, |data| {
            data.apply_change(SettingsChange::Theme(ThemeChoice::Dark));
        })
        .unwrap();
        assert_eq!(saved.data.theme(), ThemeChoice::Dark);
        assert_eq!(saved.data.default_game_language(), "ja_jp");
        let document: Value = serde_json::from_slice(
            &fs::read(root.document(Document::Settings)).expect("read settings"),
        )
        .expect("parse settings");
        assert_eq!(
            document["data"]["launcher_language"],
            serde_json::from_str::<Value>(invalid).expect("test value")
        );

        let saved = update_settings(root, |data| {
            data.apply_change(SettingsChange::LauncherLanguage(LauncherLanguage::English));
        })
        .unwrap();
        assert_eq!(saved.data.launcher_language(), LauncherLanguage::English);
        let document: Value = serde_json::from_slice(
            &fs::read(root.document(Document::Settings)).expect("read settings"),
        )
        .expect("parse settings");
        assert_eq!(document["data"]["launcher_language"], "en-US");
    }
}

#[test]
fn a_saved_download_limit_survives_renaming_and_other_settings_edits() {
    for (legacy, current, expected) in [(12, None, 12), (0, None, 256), (12, Some(40), 40)] {
        let temp = TempRoot::new();
        let paths = DataDir::isolated(temp.path()).unwrap();
        let mut old = serde_json::json!({
            "schema_version": 1,
            "data": {"max_concurrent_downloads": legacy, "theme": "dark"}
        });
        if let Some(limit) = current {
            old["data"]["download_connections"] = limit.into();
        }
        let path = seed(&paths, &old.to_string());
        assert_eq!(
            load_settings(&paths)
                .unwrap()
                .data
                .download_limits()
                .0
                .get(),
            expected
        );
        update_settings(&paths, |data| {
            data.apply_change(SettingsChange::Theme(ThemeChoice::Light));
        })
        .unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert!(saved["data"].get("max_concurrent_downloads").is_none());
        assert_eq!(
            load_settings(&paths)
                .unwrap()
                .data
                .download_limits()
                .0
                .get(),
            expected
        );
    }
}
