// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::state::load_settings;

use super::*;
use crate::test_tempfile;

#[test]
fn preferences_are_saved_independently_and_reloaded_for_new_downloads() {
    let root = test_tempfile::tempdir().unwrap();
    update_settings(root.path(), |settings| {
        settings.max_concurrent_downloads = 24;
        Ok(())
    })
    .unwrap();
    let choices = [
        (
            DownloadSource::MinecraftMetadata,
            SourcePreference::MirrorPreferred,
        ),
        (
            DownloadSource::MinecraftFiles,
            SourcePreference::OfficialOnly,
        ),
        (
            DownloadSource::MavenCentral,
            SourcePreference::MirrorPreferred,
        ),
    ];
    for (source, preference) in choices {
        save_source(root.path(), source, preference).unwrap();
    }

    let saved = load_settings(root.path()).unwrap().data;
    for (source, preference) in choices {
        assert_eq!(saved.download_source(source), preference);
    }
    assert_eq!(saved.max_concurrent_downloads, 24);
}
