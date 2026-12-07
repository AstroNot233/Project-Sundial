// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::test_support::TempRoot;
use axlauncher_domain::memory::MemoryAllocation;

#[test]
fn concurrent_updates_keep_both_language_and_theme() {
    let temp = TempRoot::new();
    let root = temp.path();
    load_settings(root).unwrap();
    let start = std::sync::Barrier::new(2);
    let language = |settings: &mut SettingsData| {
        settings.apply_change(SettingsChange::DefaultGameLanguage("zh_cn".into()));
    };
    let theme = |settings: &mut SettingsData| {
        settings.apply_change(SettingsChange::Theme(ThemeChoice::Light));
    };
    std::thread::scope(|scope| {
        scope.spawn(|| {
            start.wait();
            update_settings(root, theme).unwrap();
        });
        scope.spawn(|| {
            start.wait();
            update_settings(root, language).unwrap();
        });
    });
    let saved = load_settings(root).unwrap().data;
    assert_eq!(saved.theme(), ThemeChoice::Light);
    assert_eq!(saved.default_game_language(), "zh_cn");
}

fn seed(root: &Path, contents: &str) -> PathBuf {
    let path = Document::Settings.path(root);
    fs::create_dir_all(path.parent().unwrap()).expect("settings parent");
    fs::write(&path, contents).expect("seed");
    path
}

#[test]
fn a_missing_file_is_created_with_defaults() {
    let temp = TempRoot::new();

    let loaded = load_settings(temp.path()).expect("load");

    assert_eq!(loaded.origin, SettingsOrigin::Created);
    assert_eq!(loaded.data, SettingsData::default());

    let written = fs::read_to_string(Document::Settings.path(temp.path())).expect("read back");
    assert!(written.contains(r#""schema_version": 1"#));
    assert!(written.contains(r#""theme": "dark""#));
}

#[test]
fn minecraft_root_registration_keeps_its_id_when_settings_reopen() {
    let temp = TempRoot::new();
    let path = std::path::absolute(temp.path().join("minecraft")).unwrap();
    let registration = MinecraftRoot::new(path.clone());
    let id = registration.id();
    update_settings(temp.path(), |settings| {
        settings.apply_change(SettingsChange::AddMinecraftRoot(registration));
    })
    .unwrap();
    let reloaded = load_settings(temp.path()).unwrap().data;
    let stored = reloaded.minecraft_roots().next().unwrap();
    assert_eq!(stored.id(), id);
    assert_eq!(stored.path(), path);
    let removed = update_settings(temp.path(), |settings| {
        settings.apply_change(SettingsChange::RemoveMinecraftRoot(id));
    })
    .unwrap();
    assert!(removed.data.minecraft_roots().next().is_none());
}

#[test]
fn a_saved_theme_roundtrips() {
    let temp = TempRoot::new();
    let mut data = SettingsData::default();
    data.apply_change(SettingsChange::DefaultGameLanguage("zh_cn".into()));
    data.apply_change(SettingsChange::Theme(ThemeChoice::Light));

    save_settings(temp.path(), &data).expect("save");
    let loaded = load_settings(temp.path()).expect("load");

    assert_eq!(loaded.data, data);
    assert_eq!(loaded.origin, SettingsOrigin::Stored);
}

#[test]
fn doh_defaults_to_on_and_can_be_disabled_in_existing_settings() {
    let temp = TempRoot::new();
    seed(
        temp.path(),
        r#"{"schema_version":1,"data":{"theme":"light"}}"#,
    );
    assert!(load_settings(temp.path()).unwrap().data.use_doh());
    update_settings(temp.path(), |settings| {
        settings.apply_change(SettingsChange::Doh(false));
    })
    .unwrap();
    let loaded = load_settings(temp.path()).unwrap();
    assert!(!loaded.data.use_doh());
    assert_eq!(loaded.data.theme(), ThemeChoice::Light);
}

#[test]
fn fallen_proxy_defaults_to_off_and_can_be_enabled_in_existing_settings() {
    let temp = TempRoot::new();
    seed(
        temp.path(),
        r#"{"schema_version":1,"data":{"theme":"light"}}"#,
    );
    assert!(!load_settings(temp.path()).unwrap().data.use_fallen_proxy());
    update_settings(temp.path(), |settings| {
        settings.apply_change(SettingsChange::FallenProxy(true));
    })
    .unwrap();
    let loaded = load_settings(temp.path()).unwrap();
    assert!(loaded.data.use_fallen_proxy());
    assert_eq!(loaded.data.theme(), ThemeChoice::Light);
}

#[test]
fn memory_defaults_to_automatic_and_manual_settings_roundtrip() {
    let temp = TempRoot::new();
    seed(temp.path(), r#"{"schema_version":1,"data":{}}"#);
    assert_eq!(
        load_settings(temp.path()).unwrap().data.memory(),
        MemoryAllocation::Automatic
    );
    let heap = axlauncher_domain::memory::MaximumHeap::new(6144).unwrap();
    update_settings(temp.path(), |settings| {
        assert!(settings.replace_memory_if_current(
            MemoryAllocation::Automatic,
            MemoryAllocation::Manual(heap),
        ));
    })
    .unwrap();
    assert_eq!(
        load_settings(temp.path()).unwrap().data.memory(),
        MemoryAllocation::Manual(heap)
    );
    let written: serde_json::Value =
        serde_json::from_slice(&fs::read(Document::Settings.path(temp.path())).unwrap()).unwrap();
    assert_eq!(
        written["data"]["memory"],
        serde_json::json!({"mode": "manual", "maximum_mib": 6144})
    );
}

#[test]
fn malformed_memory_settings_do_not_quarantine_other_preferences() {
    let temp = TempRoot::new();
    for memory in [
        r#"{"mode":"manual","maximum_mib":1}"#,
        r#"{"mode":"future"}"#,
    ] {
        let json = format!(
            r#"{{"schema_version":1,"data":{{"theme":"light","default_game_language":"zh_cn","memory":{memory}}}}}"#
        );
        let path = seed(temp.path(), &json);
        let loaded = load_settings(temp.path()).unwrap();
        assert_eq!(loaded.origin, SettingsOrigin::Stored);
        assert_eq!(loaded.data.memory(), MemoryAllocation::Automatic);
        assert_eq!(loaded.data.theme(), ThemeChoice::Light);
        assert_eq!(loaded.data.default_game_language(), "zh_cn");
        assert_eq!(fs::read_to_string(path).unwrap(), json);
    }
}

#[test]
fn heap_edits_preserve_old_v1_envelopes_and_non_memory_values() {
    let temp = TempRoot::new();
    let mut old = serde_json::json!({
        "schema_version": 1, "unknown_envelope": true, "data": {
            "unknown_preference": { "preserved": 42 },
            "theme": "light",
            "memory": {"mode": "manual", "maximum_mib": 15}
        }
    });
    let path = seed(temp.path(), &old.to_string());
    let memory = MemoryAllocation::Manual(axlauncher_domain::memory::MaximumHeap::new(16).unwrap());
    let latest = update_settings(temp.path(), |data| {
        assert!(data.replace_memory_if_current(MemoryAllocation::Automatic, memory));
    })
    .unwrap();
    assert!(latest.changed);
    assert_eq!(latest.data.theme(), ThemeChoice::Light);
    assert_eq!(latest.data.memory(), memory);
    old["data"]["memory"] = serde_json::json!({"mode": "manual", "maximum_mib": 16});
    let read = || serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(read(), old);
    let unchanged = update_settings(temp.path(), |data| {
        assert!(data.replace_memory_if_current(memory, memory));
    })
    .unwrap();
    assert!(!unchanged.changed);
    assert_eq!(read(), old);
}
#[test]
fn an_unreadable_document_is_quarantined_and_defaults_apply() {
    let temp = TempRoot::new();
    seed(temp.path(), "{ not a document }");
    let existing = ManagedFile::SettingsQuarantine(0).path(temp.path());
    fs::write(&existing, "existing backup").unwrap();
    let loaded = load_settings(temp.path()).expect("load");

    assert_eq!(loaded.data, SettingsData::default());
    let SettingsOrigin::Quarantined { path } = &loaded.origin else {
        panic!("expected quarantine, got {:?}", loaded.origin);
    };
    assert_eq!(
        fs::read_to_string(path).expect("kept bytes"),
        "{ not a document }"
    );
    assert_eq!(path, &ManagedFile::SettingsQuarantine(1).path(temp.path()));
    assert_eq!(path.parent(), Document::Settings.path(temp.path()).parent());
    assert_eq!(fs::read_to_string(existing).unwrap(), "existing backup");
    assert!(Document::Settings.path(temp.path()).is_file());
}

#[test]
fn a_document_from_another_schema_is_read_only() {
    let temp = TempRoot::new();
    let contents = r#"{"schema_version":2,"data":{"theme":"light"}}"#;
    let path = seed(temp.path(), contents);
    let before = fs::read(&path).expect("before");

    let loaded = load_settings(temp.path()).expect("load");

    assert_eq!(
        loaded.origin,
        SettingsOrigin::ReadOnlyOtherSchema { found: 2 }
    );
    assert_eq!(loaded.data, SettingsData::default());
    assert_eq!(fs::read(&path).expect("after"), before);
}

#[test]
fn saving_over_another_schema_is_refused() {
    let temp = TempRoot::new();
    let contents = r#"{"schema_version":2,"data":{"theme":"light"}}"#;
    let path = seed(temp.path(), contents);
    let before = fs::read(&path).expect("before");

    let error = save_settings(temp.path(), &SettingsData::default()).expect_err("must refuse");

    assert!(matches!(
        error,
        SettingsError::RefusedSchema { found: 2, .. }
    ));
    assert_eq!(fs::read(&path).expect("after"), before);
}

#[test]
fn saving_over_an_unreadable_document_is_refused() {
    let temp = TempRoot::new();
    let path = seed(temp.path(), "{ broken");
    let before = fs::read(&path).expect("before");

    let error = save_settings(temp.path(), &SettingsData::default()).expect_err("must refuse");

    assert!(matches!(error, SettingsError::RefusedUnreadable { .. }));
    assert_eq!(fs::read(&path).expect("after"), before);
}

#[test]
fn saving_preserves_fields_written_by_a_newer_build() {
    let temp = TempRoot::new();
    seed(
        temp.path(),
        r#"{"schema_version":1,"data":{"theme":"light","future_setting":true}}"#,
    );

    let mut settings = load_settings(temp.path()).expect("load").data;
    settings.apply_change(SettingsChange::Theme(ThemeChoice::Dark));
    save_settings(temp.path(), &settings).expect("save");

    let text = fs::read_to_string(Document::Settings.path(temp.path())).expect("read");
    assert!(text.contains("future_setting"), "{text}");
    assert!(text.contains("\"theme\": \"dark\""), "{text}");
}

#[test]
fn the_launcher_language_defaults_and_persists_independently_of_minecraft() {
    let temp = TempRoot::new();
    let root = temp.path();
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
        let root = temp.path();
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
            &fs::read(Document::Settings.path(root)).expect("read settings"),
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
            &fs::read(Document::Settings.path(root)).expect("read settings"),
        )
        .expect("parse settings");
        assert_eq!(document["data"]["launcher_language"], "en-US");
    }
}

#[test]
fn a_saved_download_limit_survives_renaming_and_other_settings_edits() {
    for (legacy, current, expected) in [(12, None, 12), (0, None, 256), (12, Some(40), 40)] {
        let temp = TempRoot::new();
        let mut old = serde_json::json!({
            "schema_version": 1,
            "data": {"max_concurrent_downloads": legacy, "theme": "dark"}
        });
        if let Some(limit) = current {
            old["data"]["download_connections"] = limit.into();
        }
        let path = seed(temp.path(), &old.to_string());
        assert_eq!(
            load_settings(temp.path())
                .unwrap()
                .data
                .download_limits()
                .0
                .get(),
            expected
        );
        update_settings(temp.path(), |data| {
            data.apply_change(SettingsChange::Theme(ThemeChoice::Light));
        })
        .unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert!(saved["data"].get("max_concurrent_downloads").is_none());
        assert_eq!(
            load_settings(temp.path())
                .unwrap()
                .data
                .download_limits()
                .0
                .get(),
            expected
        );
    }
}
