// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use axlauncher_domain::memory::MemoryAllocation;
use axlauncher_event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, PostHook, Registration,
    ScopedRegistration,
};
use axlauncher_storage::Document;

use super::*;
use crate::desktop::events::DesktopLifecycle;
use crate::desktop::instance_settings::EditError;
use crate::desktop::settings::{
    DownloadSource, SettingsChangeView, SettingsClient, SettingsCommandError, SettingsCommitted,
    SettingsOriginView, SettingsOutcome, SettingsReply, SettingsRequest, SettingsRequestSettled,
    SourcePreference, ThemeChoice,
};
use axlauncher_scheduler_backend::SchedulerError;

const DEADLINE: Duration = Duration::from_secs(5);

struct Commits {
    sender: mpsc::Sender<EventEnvelope<SettingsCommitted>>,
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
            .send(event.clone())
            .map_err(|_| CallbackError::Permanent)
    }
}

struct Settled {
    sender: mpsc::Sender<EventEnvelope<SettingsRequestSettled>>,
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
            .send(event.clone())
            .map_err(|_| CallbackError::Permanent)
    }
}

struct Fixture {
    _registration: ScopedRegistration,
    _settled_registration: ScopedRegistration,
    service: SettingsClient,
    lifecycle: DesktopLifecycle,
    commits: mpsc::Receiver<EventEnvelope<SettingsCommitted>>,
    settled: mpsc::Receiver<EventEnvelope<SettingsRequestSettled>>,
    order: Arc<Mutex<Vec<&'static str>>>,
    data: DataDir,
    _root: tempfile::TempDir,
}

fn fixture() -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config");
    let data = DataDir::from_resolved_roots(
        axlauncher_storage::RunMode::Installed,
        config.clone(),
        config.join(".axolotl"),
        config.join("cache"),
        root.path().join("tmp"),
    )
    .unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let service = SettingsClient::new(data.clone(), &lifecycle.events());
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

fn reply(
    reply: SettingsReply,
) -> Result<Option<crate::desktop::events::EventView<SettingsCommitted>>, SettingsCommandError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(reply)
}

#[test]
fn a_theme_command_writes_then_publishes_the_committed_snapshot() {
    let fixture = fixture();
    let returned = reply(
        fixture
            .service
            .submit(SettingsRequest::Theme(ThemeChoice::Light)),
    )
    .unwrap()
    .unwrap();
    let snapshot = returned.payload().snapshot();
    assert_eq!(snapshot.theme(), ThemeChoice::Light);
    assert_eq!(snapshot.origin(), &SettingsOriginView::Stored);

    let event = fixture.commits.recv_timeout(DEADLINE).unwrap();
    assert_eq!(event.metadata(), returned.metadata());
    assert_eq!(event.metadata().state_version.unwrap().get(), 1);
    assert_eq!(event.metadata().schema_version.get(), 2);
    assert!(matches!(
        event.payload().change(),
        SettingsChangeView::Theme(ThemeChoice::Light)
    ));
    let settled = fixture.settled.recv_timeout(DEADLINE).unwrap();
    assert_eq!(settled.payload().outcome(), SettingsOutcome::Committed);
    let (terminal, state) = (settled.metadata(), event.metadata());
    assert_eq!(terminal.schema_version.get(), 2);
    assert_eq!(terminal.state_version, state.state_version);
    assert_eq!(terminal.causation_id, state.causation_id);
    assert_eq!(terminal.correlation_id, state.correlation_id);
    assert_ne!(terminal.id, state.id);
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

    let unchanged = reply(
        fixture
            .service
            .submit(SettingsRequest::Theme(ThemeChoice::Light)),
    )
    .unwrap();
    assert!(unchanged.is_none());
    assert_unversioned_terminal(&fixture, SettingsOutcome::Unchanged);
    let changed = reply(
        fixture
            .service
            .submit(SettingsRequest::Theme(ThemeChoice::Dark)),
    )
    .unwrap()
    .unwrap();
    assert_eq!(changed.metadata().state_version.unwrap().get(), 2);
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
    let unchanged = reply(fixture.service.submit(SettingsRequest::Environment {
        theme: None,
        default_game_language: None,
    }))
    .unwrap();
    assert!(unchanged.is_none());
    assert_unversioned_terminal(&fixture, SettingsOutcome::Unchanged);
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
    assert_unversioned_terminal(&fixture, SettingsOutcome::Failed);
    assert_eq!(
        SettingsClient::load(&fixture.data)
            .unwrap()
            .default_game_language(),
        ""
    );
}

#[test]
fn an_invalid_heap_settles_without_a_write() {
    let fixture = fixture();
    let (pending, _) = fixture
        .service
        .submit_global_heap(MemoryAllocation::Automatic, GlobalHeap::ManualMib(15));
    assert!(matches!(
        reply(pending),
        Err(SettingsCommandError::HeapEdit(EditError::InvalidHeap))
    ));
    assert_unversioned_terminal(&fixture, SettingsOutcome::Failed);
    assert!(!fixture.data.document(Document::Settings).exists());
}

#[test]
fn heap_edits_share_the_settings_lane_in_submission_order() {
    let fixture = fixture();
    let lock = fixture.data.lock_document(Document::Settings).unwrap();
    let theme = fixture
        .service
        .submit(SettingsRequest::Theme(ThemeChoice::Light));
    let (heap, _) = fixture
        .service
        .submit_global_heap(MemoryAllocation::Automatic, GlobalHeap::ManualMib(16));
    drop(lock);
    let theme = reply(theme).unwrap().unwrap();
    let heap = reply(heap).unwrap().unwrap();
    assert_eq!(theme.metadata().state_version.unwrap().get(), 1);
    assert_eq!(heap.metadata().state_version.unwrap().get(), 2);
    let saved = SettingsClient::load(&fixture.data).unwrap();
    assert_eq!(saved.theme(), ThemeChoice::Light);
    assert_eq!(
        saved.memory(),
        MemoryAllocation::Manual(axlauncher_domain::memory::MaximumHeap::new(16).unwrap())
    );
    let (same, _) = fixture
        .service
        .submit_global_heap(saved.memory(), GlobalHeap::ManualMib(16));
    assert!(reply(same).unwrap().is_none());
}

#[test]
fn cancelling_a_queued_heap_edit_settles_once_without_a_write() {
    let fixture = fixture();
    let lock = fixture.data.lock_document(Document::Settings).unwrap();
    let before = fixture
        .service
        .submit(SettingsRequest::Theme(ThemeChoice::Light));
    let (pending, cancel) = fixture
        .service
        .submit_global_heap(MemoryAllocation::Automatic, GlobalHeap::ManualMib(2048));
    cancel.cancel();
    drop(lock);
    reply(before).unwrap().unwrap();
    fixture.commits.recv_timeout(DEADLINE).unwrap();
    fixture.settled.recv_timeout(DEADLINE).unwrap();
    assert!(matches!(
        reply(pending),
        Err(SettingsCommandError::Scheduler(SchedulerError::Cancelled))
    ));
    assert_unversioned_terminal(&fixture, SettingsOutcome::Failed);
    let saved = SettingsClient::load(&fixture.data).unwrap();
    assert_eq!(saved.theme(), ThemeChoice::Light);
    assert_eq!(saved.memory(), MemoryAllocation::Automatic);
}

fn assert_unversioned_terminal(fixture: &Fixture, outcome: SettingsOutcome) {
    let terminal = fixture.settled.recv_timeout(DEADLINE).unwrap();
    assert_eq!(terminal.payload().outcome(), outcome);
    assert_eq!(terminal.metadata().state_version, None);
    assert!(fixture.settled.try_recv().is_err());
    assert!(fixture.commits.try_recv().is_err());
}

#[test]
fn environment_and_source_commands_commit_once() {
    let fixture = fixture();
    let commit = reply(fixture.service.submit(SettingsRequest::Environment {
        theme: Some(ThemeChoice::Light),
        default_game_language: Some("ja_jp".into()),
    }))
    .unwrap()
    .unwrap();
    assert_eq!(commit.payload().snapshot().default_game_language(), "ja_jp");
    let _ = fixture.commits.recv_timeout(DEADLINE).unwrap();
    let _ = fixture.settled.recv_timeout(DEADLINE).unwrap();

    reply(fixture.service.submit(SettingsRequest::DownloadLimits {
        connections: NonZeroU32::new(24).unwrap(),
        bytes_per_second: std::num::NonZeroU64::new(8192),
    }))
    .unwrap();
    reply(fixture.service.submit(SettingsRequest::DownloadSource(
        DownloadSource::MinecraftMetadata,
        SourcePreference::MirrorPreferred,
    )))
    .unwrap();
    reply(fixture.service.submit(SettingsRequest::FallenProxy(true))).unwrap();
    reply(fixture.service.submit(SettingsRequest::Doh(false))).unwrap();

    let loaded = SettingsClient::load(&fixture.data).unwrap();
    assert_eq!(loaded.download_connections().get(), 24);
    assert!(loaded.service_sources().fallen_proxy());
    assert!(!loaded.use_doh());
    assert_eq!(
        axlauncher_worker::dns_resolution(),
        axlauncher_network::DnsResolution::System
    );
    assert_eq!(loaded.download_speed_limit().unwrap().get(), 8192);
}

#[test]
fn a_closed_bus_rejects_before_the_write() {
    let mut fixture = fixture();
    let settings_file = SettingsClient::data_directory_summary(&fixture.data.clone().into())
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
    let lock = fixture.data.lock_document(Document::Settings).unwrap();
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
    let lock = fixture.data.lock_document(Document::Settings).unwrap();
    let first = fixture
        .service
        .submit(SettingsRequest::Theme(ThemeChoice::Light));
    let second = fixture
        .service
        .submit(SettingsRequest::Theme(ThemeChoice::Dark));
    let reaper = fixture.lifecycle.begin_shutdown().unwrap();
    drop(lock);
    reaper.join().unwrap();
    let second = reply(second).unwrap().unwrap();
    let first = reply(first).unwrap().unwrap();
    for (version, theme, commit) in [
        (1, ThemeChoice::Light, first),
        (2, ThemeChoice::Dark, second),
    ] {
        let published = fixture.commits.recv_timeout(DEADLINE).unwrap();
        let terminal = fixture.settled.recv_timeout(DEADLINE).unwrap();
        let metadata = commit.metadata();
        assert_eq!(commit.payload().snapshot().theme(), theme);
        assert_eq!(metadata.state_version.unwrap().get(), version);
        assert_eq!(metadata, published.metadata());
        assert_eq!(terminal.metadata().state_version, metadata.state_version);
    }
}
#[path = "roots.rs"]
mod roots;

#[test]
fn the_data_directory_summary_matches_the_bound_directory() {
    let fixture = fixture();
    let summary = SettingsClient::data_directory_summary(&fixture.data.clone().into());
    assert_eq!(summary.root(), fixture.data.identity());
    assert_eq!(
        summary.settings_file(),
        fixture.data.document(Document::Settings)
    );
}

#[test]
fn a_quarantined_document_is_reported_as_a_view_origin() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let path = data.document(Document::Settings);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"{ not settings").unwrap();

    let loaded = SettingsClient::load(&data).unwrap();
    assert!(matches!(
        loaded.origin(),
        SettingsOriginView::Quarantined { .. }
    ));
}
