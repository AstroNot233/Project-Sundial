// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU32;

use axlauncher_core::desktop::events::DesktopLifecycle;
use axlauncher_core::desktop::settings::{DesktopSettings, DownloadSource, SourcePreference};
use axlauncher_core::storage::DataDir;

use crate::test_tempfile;

#[test]
fn preferences_are_saved_independently_and_reloaded_for_new_downloads() {
    let root = test_tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let settings = DesktopSettings::new(data.clone(), &lifecycle.events());
    settings
        .set_download_concurrency(NonZeroU32::new(24).unwrap())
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
        settings.set_download_source(source, preference).unwrap();
    }

    let saved = DesktopSettings::load(&data).unwrap();
    for (source, preference) in choices {
        assert_eq!(saved.download_source(source), preference);
    }
    assert_eq!(saved.max_concurrent_downloads(), 24);
}
