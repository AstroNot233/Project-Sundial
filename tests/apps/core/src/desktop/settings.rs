// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use axlauncher_event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, PostHook, Registration,
    ScopedRegistration,
};
use axlauncher_storage::{DataPath, Document};

use super::*;
use crate::desktop::events::DesktopLifecycle;
use crate::desktop::settings::{
    DownloadOptions, SettingsChangeView, SettingsClient, SettingsCommandError, SettingsCommitted,
    SettingsOriginView, SettingsOutcome, SettingsReply, SettingsRequest, SettingsRequestSettled,
    ThemeChoice,
};
use axlauncher_scheduler_backend::SchedulerError;

const DEADLINE: Duration = Duration::from_secs(5);

struct Commits {
    sender: mpsc::Sender<SettingsCommitted>,
    order: Arc<Mutex<Vec<&'static str>>>,
}

impl PostHook<SettingsCommitted> for Commits {
    async fn after(
        &self,
        event: &EventEnvelope<SettingsCommitted>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.order
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push("committed");
        self.sender
            .send(event.payload().clone())
            .map_err(|_| CallbackError::Permanent)
    }
}

struct Settled {
    sender: mpsc::Sender<SettingsRequestSettled>,
    order: Arc<Mutex<Vec<&'static str>>>,
}

impl PostHook<SettingsRequestSettled> for Settled {
    async fn after(
        &self,
        event: &EventEnvelope<SettingsRequestSettled>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.order
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push("settled");
        self.sender
            .send(*event.payload())
            .map_err(|_| CallbackError::Permanent)
    }
}

struct Fixture {
    _registration: ScopedRegistration,
    _settled_registration: ScopedRegistration,
    service: DesktopSettings,
    lifecycle: DesktopLifecycle,
    commits: mpsc::Receiver<SettingsCommitted>,
    settled: mpsc::Receiver<SettingsRequestSettled>,
    order: Arc<Mutex<Vec<&'static str>>>,
    data: DataDir,
    _root: tempfile::TempDir,
}

fn fixture() -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let service = DesktopSettings::new(data.clone(), &lifecycle.events());
    let (sent, commits) = mpsc::channel();
    let (settled_sent, settled) = mpsc::channel();
    let order = Arc::new(Mutex::new(Vec::new()));
    let registration = lifecycle
        .events()
        .register(
            service.scope(),
            Registration::post_hook(
                CallbackOptions::new("settings-commits", 0, DEADLINE),
                Commits {
                    sender: sent,
                    order: Arc::clone(&order),
                },
            ),
        )
        .unwrap();
    let settled_registration = lifecycle
        .events()
        .register(
            service.scope(),
            Registration::post_hook(
                CallbackOptions::new("settings-settled", 0, DEADLINE),
                Settled {
                    sender: settled_sent,
                    order: Arc::clone(&order),
                },
            ),
        )
        .unwrap();
    Fixture {
        _registration: registration,
        _settled_registration: settled_registration,
        service,
        lifecycle,
        commits,
        settled,
        order,
        data,
        _root: root,
    }
}

fn reply(reply: SettingsReply) -> Result<SettingsSnapshot, SettingsCommandError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(reply)
}

#[test]
fn a_theme_command_writes_then_publishes_the_committed_snapshot() {
    let fixture = fixture();
    let snapshot = reply(
        fixture
            .service
            .submit(SettingsRequest::Theme(ThemeChoice::Light)),
    )
    .unwrap();
    assert_eq!(snapshot.theme(), ThemeChoice::Light);
    assert_eq!(snapshot.origin(), &SettingsOriginView::Stored);

    let event = fixture.commits.recv_timeout(DEADLINE).unwrap();
    assert_eq!(event.revision(), 1);
    assert!(matches!(
        event.change(),
        SettingsChangeView::Theme(ThemeChoice::Light)
    ));
    assert_eq!(
        fixture.settled.recv_timeout(DEADLINE).unwrap().outcome(),
        SettingsOutcome::Committed
    );
    assert_eq!(
        *fixture
            .order
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        ["committed", "settled"]
    );
    assert!(fixture.settled.try_recv().is_err());
    assert_eq!(
        SettingsClient::load(&fixture.data).unwrap().theme(),
        ThemeChoice::Light
    );
}

#[test]
fn setting_the_current_theme_again_publishes_only_a_settled_terminal() {
    let fixture = fixture();
    reply(
        fixture
            .service
            .submit(SettingsRequest::Theme(ThemeChoice::Light)),
    )
    .unwrap();
    let _ = fixture.commits.recv_timeout(DEADLINE).unwrap();
    let _ = fixture.settled.recv_timeout(DEADLINE).unwrap();

    reply(
        fixture
            .service
            .submit(SettingsRequest::Theme(ThemeChoice::Light)),
    )
    .unwrap();
    assert!(fixture.commits.try_recv().is_err());
    assert_eq!(
        fixture.settled.recv_timeout(DEADLINE).unwrap().outcome(),
        SettingsOutcome::Unchanged
    );
}

#[test]
fn an_empty_environment_save_publishes_only_an_unchanged_terminal() {
    let fixture = fixture();
    reply(
        fixture
            .service
            .submit(SettingsRequest::Theme(ThemeChoice::Light)),
    )
    .unwrap();
    let _ = fixture.commits.recv_timeout(DEADLINE).unwrap();
    let _ = fixture.settled.recv_timeout(DEADLINE).unwrap();
    reply(fixture.service.submit(SettingsRequest::Environment {
        theme: None,
        default_game_language: None,
    }))
    .unwrap();
    assert!(fixture.commits.try_recv().is_err());
    assert_eq!(
        fixture.settled.recv_timeout(DEADLINE).unwrap().outcome(),
        SettingsOutcome::Unchanged
    );
}

#[test]
fn an_invalid_language_publishes_one_failed_terminal() {
    let fixture = fixture();
    let error = reply(
        fixture
            .service
            .submit(SettingsRequest::DefaultGameLanguage("not a locale!".into())),
    )
    .unwrap_err();
    assert!(matches!(error, SettingsCommandError::InvalidGameLanguage));
    assert!(fixture.commits.try_recv().is_err());
    assert_eq!(
        fixture.settled.recv_timeout(DEADLINE).unwrap().outcome(),
        SettingsOutcome::Failed
    );
    assert_eq!(
        SettingsClient::load(&fixture.data)
            .unwrap()
            .default_game_language(),
        ""
    );
}

#[test]
fn environment_and_source_commands_commit_once() {
    let fixture = fixture();
    let snapshot = reply(fixture.service.submit(SettingsRequest::Environment {
        theme: Some(ThemeChoice::Light),
        default_game_language: Some("ja_jp".into()),
    }))
    .unwrap();
    assert_eq!(snapshot.default_game_language(), "ja_jp");
    let _ = fixture.commits.recv_timeout(DEADLINE).unwrap();
    let _ = fixture.settled.recv_timeout(DEADLINE).unwrap();

    reply(fixture.service.submit(SettingsRequest::DownloadConcurrency(
        NonZeroU32::new(24).unwrap(),
    )))
    .unwrap();
    reply(fixture.service.submit(SettingsRequest::DownloadSource(
        DownloadSource::MinecraftMetadata,
        SourcePreference::MirrorPreferred,
    )))
    .unwrap();
    reply(fixture.service.submit(SettingsRequest::FallenProxy(true))).unwrap();

    let loaded = SettingsClient::load(&fixture.data).unwrap();
    assert_eq!(loaded.max_concurrent_downloads(), 24);
    assert!(loaded.service_sources().fallen_proxy());
    assert_eq!(
        DownloadOptions::from_snapshot(Some(&loaded)).concurrency(),
        24
    );
}

#[test]
fn a_closed_bus_rejects_before_the_write() {
    let mut fixture = fixture();
    let settings_file = fixture
        .service
        .data_directory_summary()
        .settings_file()
        .to_owned();
    let reaper = fixture.lifecycle.begin_shutdown().unwrap();
    reaper.join().unwrap();

    let error = reply(
        fixture
            .service
            .submit(SettingsRequest::Theme(ThemeChoice::Light)),
    )
    .unwrap_err();
    assert!(matches!(
        error,
        SettingsCommandError::Scheduler(SchedulerError::Closed)
    ));
    assert!(!settings_file.exists());
    assert_eq!(
        SettingsClient::load(&fixture.data).unwrap().theme(),
        ThemeChoice::Dark
    );
}

#[test]
fn submitting_a_settings_write_does_not_wait_for_the_document_lock() {
    let fixture = fixture();
    let lock = Document::Settings
        .lock(fixture.data.path(DataPath::Root))
        .unwrap();
    let started = Instant::now();
    let pending = fixture
        .service
        .submit(SettingsRequest::Theme(ThemeChoice::Light));
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "submission waited for the settings document lock"
    );
    drop(lock);
    reply(pending).unwrap();
}

#[test]
fn shutdown_drains_queued_settings_while_the_terminal_bus_is_open() {
    let mut fixture = fixture();
    let lock = Document::Settings
        .lock(fixture.data.path(DataPath::Root))
        .unwrap();
    let first = fixture
        .service
        .submit(SettingsRequest::Theme(ThemeChoice::Light));
    let second = fixture
        .service
        .submit(SettingsRequest::Theme(ThemeChoice::Dark));
    let reaper = fixture.lifecycle.begin_shutdown().unwrap();
    drop(lock);
    reaper.join().unwrap();
    assert_eq!(reply(first).unwrap().theme(), ThemeChoice::Light);
    assert_eq!(reply(second).unwrap().theme(), ThemeChoice::Dark);
    assert_eq!(
        fixture.settled.recv_timeout(DEADLINE).unwrap().outcome(),
        SettingsOutcome::Committed
    );
    assert_eq!(
        fixture.settled.recv_timeout(DEADLINE).unwrap().outcome(),
        SettingsOutcome::Committed
    );
}

#[test]
fn the_data_directory_summary_matches_the_bound_directory() {
    let fixture = fixture();
    let summary = fixture.service.data_directory_summary();
    assert_eq!(summary.root(), fixture.data.path(DataPath::Root));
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

    let loaded = SettingsClient::load(&data).unwrap();
    assert!(matches!(
        loaded.origin(),
        SettingsOriginView::Quarantined { .. }
    ));
}
