// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU32;
use std::sync::mpsc;
use std::time::Duration;

use axlauncher_event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, PostHook, Registration,
    ReserveError, ScopedRegistration,
};
use axlauncher_storage::{DataPath, Document};

use super::*;
use crate::desktop::events::DesktopLifecycle;
use crate::desktop::settings::DownloadOptions;

struct Commits(mpsc::Sender<SettingsCommitted>);

impl PostHook<SettingsCommitted> for Commits {
    async fn after(
        &self,
        event: &EventEnvelope<SettingsCommitted>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0
            .send(event.payload().clone())
            .map_err(|_| CallbackError::Permanent)
    }
}

struct Fixture {
    _registration: ScopedRegistration,
    service: DesktopSettings,
    lifecycle: DesktopLifecycle,
    commits: mpsc::Receiver<SettingsCommitted>,
    data: DataDir,
    _root: tempfile::TempDir,
}

fn fixture() -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let service = DesktopSettings::new(data.clone(), &lifecycle.events());
    let (sent, commits) = mpsc::channel();
    let registration = lifecycle
        .events()
        .register(
            service.scope(),
            Registration::post_hook(
                CallbackOptions::new("settings-test", 0, Duration::from_secs(5)),
                Commits(sent),
            ),
        )
        .unwrap();
    Fixture {
        _registration: registration,
        service,
        lifecycle,
        commits,
        data,
        _root: root,
    }
}

#[test]
fn a_theme_command_writes_then_publishes_the_committed_snapshot() {
    let fixture = fixture();
    let snapshot = fixture.service.set_theme(ThemeChoice::Light).unwrap();
    assert_eq!(snapshot.theme(), ThemeChoice::Light);
    assert_eq!(snapshot.origin(), &SettingsOriginView::Stored);

    let event = fixture
        .commits
        .recv_timeout(Duration::from_secs(5))
        .unwrap();
    assert_eq!(event.revision(), 1);
    assert!(matches!(
        event.change(),
        SettingsChangeView::Theme(ThemeChoice::Light)
    ));
    assert_eq!(event.snapshot().theme(), ThemeChoice::Light);

    let loaded = DesktopSettings::load(&fixture.data).unwrap();
    assert_eq!(loaded.theme(), ThemeChoice::Light);
    assert_eq!(loaded.origin(), &SettingsOriginView::Stored);
}

#[test]
fn setting_the_current_theme_again_publishes_nothing() {
    let fixture = fixture();
    fixture.service.set_theme(ThemeChoice::Light).unwrap();
    let event = fixture
        .commits
        .recv_timeout(Duration::from_secs(5))
        .unwrap();
    assert_eq!(event.revision(), 1);

    let snapshot = fixture.service.set_theme(ThemeChoice::Light).unwrap();
    assert_eq!(snapshot.theme(), ThemeChoice::Light);
    assert!(
        fixture
            .commits
            .recv_timeout(Duration::from_millis(250))
            .is_err()
    );
    assert_eq!(
        DesktopSettings::load(&fixture.data).unwrap().theme(),
        ThemeChoice::Light
    );
}

#[test]
fn language_commands_commit_in_order() {
    let fixture = fixture();
    fixture
        .service
        .set_launcher_language(LauncherLanguage::SimplifiedChinese)
        .unwrap();
    fixture.service.set_default_game_language("ja-JP").unwrap();

    let first = fixture
        .commits
        .recv_timeout(Duration::from_secs(5))
        .unwrap();
    let second = fixture
        .commits
        .recv_timeout(Duration::from_secs(5))
        .unwrap();
    assert_eq!(first.revision(), 1);
    assert_eq!(second.revision(), 2);
    assert!(matches!(
        first.change(),
        SettingsChangeView::LauncherLanguage(LauncherLanguage::SimplifiedChinese)
    ));
    assert!(matches!(
        second.change(),
        SettingsChangeView::DefaultGameLanguage(language) if language == "ja_jp"
    ));

    let loaded = DesktopSettings::load(&fixture.data).unwrap();
    assert_eq!(
        loaded.launcher_language(),
        LauncherLanguage::SimplifiedChinese
    );
    assert_eq!(loaded.default_game_language(), "ja_jp");
}

#[test]
fn an_invalid_game_language_does_not_write_or_publish() {
    let fixture = fixture();
    let error = fixture
        .service
        .set_default_game_language("not a locale!")
        .unwrap_err();
    assert!(matches!(error, SettingsCommandError::InvalidGameLanguage));
    assert!(fixture.commits.try_recv().is_err());

    let loaded = DesktopSettings::load(&fixture.data).unwrap();
    assert_eq!(loaded.default_game_language(), "");
}

#[test]
fn the_environment_command_commits_both_preferences_once() {
    let fixture = fixture();
    let snapshot = fixture
        .service
        .save_environment(Some(ThemeChoice::Light), Some("ja_jp".into()))
        .unwrap();
    assert_eq!(snapshot.theme(), ThemeChoice::Light);
    assert_eq!(snapshot.default_game_language(), "ja_jp");

    let event = fixture
        .commits
        .recv_timeout(Duration::from_secs(5))
        .unwrap();
    assert_eq!(event.revision(), 1);
    assert!(matches!(
        event.change(),
        SettingsChangeView::Environment {
            theme: Some(ThemeChoice::Light),
            default_game_language: Some(language),
        } if language == "ja_jp"
    ));
    assert!(fixture.commits.try_recv().is_err());
}

#[test]
fn service_sources_and_download_concurrency_round_trip() {
    let fixture = fixture();
    fixture
        .service
        .set_download_concurrency(NonZeroU32::new(24).unwrap())
        .unwrap();
    fixture
        .service
        .set_download_source(
            DownloadSource::MinecraftMetadata,
            SourcePreference::MirrorPreferred,
        )
        .unwrap();
    fixture.service.set_fallen_proxy(true).unwrap();

    let loaded = DesktopSettings::load(&fixture.data).unwrap();
    assert_eq!(loaded.max_concurrent_downloads(), 24);
    let sources = loaded.service_sources();
    assert_eq!(
        sources.preference(DownloadSource::MinecraftMetadata),
        SourcePreference::MirrorPreferred
    );
    assert!(sources.fallen_proxy());
    let options = DownloadOptions::from_snapshot(Some(&loaded));
    assert_eq!(options.concurrency(), 24);
}

#[test]
fn a_closed_bus_rejects_the_command_before_the_write() {
    let mut fixture = fixture();
    let settings_file = fixture
        .service
        .data_directory_summary()
        .settings_file()
        .to_owned();
    let reaper = fixture.lifecycle.begin_shutdown().unwrap();
    reaper.join().unwrap();

    let error = fixture.service.set_theme(ThemeChoice::Light).unwrap_err();
    assert!(matches!(
        error,
        SettingsCommandError::Admission(ReserveError::Closed)
    ));
    assert!(!settings_file.exists());
    assert_eq!(
        DesktopSettings::load(&fixture.data).unwrap().theme(),
        ThemeChoice::Dark
    );
}

#[test]
fn the_data_directory_summary_matches_the_bound_directory() {
    let fixture = fixture();
    let summary = fixture.service.data_directory_summary();
    assert_eq!(summary.root(), fixture.data.path(DataPath::Root));
    assert_eq!(summary.profiles(), fixture.data.path(DataPath::Profiles));
    assert_eq!(
        summary.settings_file(),
        Document::Settings.path(fixture.data.path(DataPath::Root))
    );
}

#[test]
fn a_quarantined_document_is_reported_as_a_view_origin() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    std::fs::write(
        Document::Settings.path(data.path(DataPath::Root)),
        b"{ not settings",
    )
    .unwrap();

    let loaded = DesktopSettings::load(&data).unwrap();
    assert!(matches!(
        loaded.origin(),
        SettingsOriginView::Quarantined { .. }
    ));
}
