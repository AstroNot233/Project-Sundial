// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU32;

use axlauncher_core::desktop::events::DesktopLifecycle;
use axlauncher_core::desktop::settings::{
    DownloadSource, SettingsClient, SettingsRequest, SourcePreference,
};
use axlauncher_core::storage::DataDir;

use crate::test_tempfile;

fn reply(reply: axlauncher_core::desktop::settings::SettingsReply) -> Result<(), String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?
        .block_on(reply)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[test]
fn preferences_are_saved_independently_and_reloaded_for_new_downloads() {
    let root = test_tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let (_, settings) = axlauncher_core::desktop::bootstrap::load_startup_with_events(
        data.clone(),
        &lifecycle.events(),
    );
    let settings = settings.unwrap();
    reply(settings.submit(SettingsRequest::DownloadConcurrency(
        NonZeroU32::new(24).unwrap(),
    )))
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
        reply(settings.submit(SettingsRequest::DownloadSource(source, preference))).unwrap();
    }

    let saved = SettingsClient::load(&data).unwrap();
    for (source, preference) in choices {
        assert_eq!(saved.download_source(source), preference);
    }
    assert_eq!(saved.max_concurrent_downloads(), 24);
}
