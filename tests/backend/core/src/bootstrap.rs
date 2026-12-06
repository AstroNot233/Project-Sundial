// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::mpsc;
use std::time::Duration;

use axlauncher_event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, EventScope, PostHook,
    Registration,
};
use axlauncher_storage::DataPath;
use axlauncher_storage::{Document, directory_id};

use crate::desktop::events::LifecycleEvent;

use super::*;

#[test]
fn startup_resolves_the_selected_l3_only_when_its_directory_exists() {
    use crate::desktop::bootstrap::prepare_data_directory;

    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path()).unwrap();
    let prepared = prepare_data_directory(data.clone()).unwrap();
    assert_eq!(prepared.layers().account(), None);
    assert!(Document::Archive.path(data.layers().archive()).is_file());

    let account_id = directory_id::encode(*uuid::Uuid::new_v4().as_bytes());
    axlauncher_state::archives::set_selected_account(
        data.layers().archive(),
        Some(account_id.clone()),
    )
    .unwrap();
    assert_eq!(
        prepare_data_directory(data.clone())
            .unwrap()
            .layers()
            .account(),
        None
    );

    let account = data.layers().archive().join(&account_id);
    std::fs::create_dir_all(account.join(".axolotl")).unwrap();
    assert_eq!(
        prepare_data_directory(data).unwrap().layers().account(),
        Some(account.as_path())
    );
}

struct Stages(mpsc::Sender<LifecycleEvent>);

impl PostHook<LifecycleEvent> for Stages {
    async fn after(
        &self,
        event: &EventEnvelope<LifecycleEvent>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0.send(*event.payload()).unwrap();
        Ok(())
    }
}

#[test]
fn startup_reports_path_failure_and_partial_discovery_without_changing_loaded_state() {
    let temporary = tempfile::tempdir().unwrap();
    let paths = DataDir::isolated(temporary.path()).unwrap();
    std::fs::create_dir_all(paths.path(DataPath::Workspace)).unwrap();
    std::fs::write(paths.path(DataPath::Profiles), b"not a directory").unwrap();
    let (partial, events) = observe_startup(Ok(paths));
    assert!(partial.state.settings.is_some());
    assert_eq!(partial.instances[0].1.issues.len(), 1);
    assert_eq!(events[0].status, StageStatus::Ready);
    assert_eq!(events[2].status, StageStatus::Partial);
    assert_eq!(events[3].status, StageStatus::Deferred);
    assert_eq!(events[4].status, StageStatus::Deferred);

    let (failed, events) = observe_startup(Err(std::io::Error::other("fixture path failure")));
    assert!(failed.state.paths.is_none());
    assert_eq!(failed.state.notice.as_deref(), Some("fixture path failure"));
    assert_eq!(events[0].status, StageStatus::Failed);
    assert_eq!(events[2].status, StageStatus::Failed);
    assert_eq!(events[3].status, StageStatus::Unavailable);
    assert_eq!(events[4].status, StageStatus::Unavailable);
}

#[test]
fn startup_keeps_the_resolved_archive_when_settings_contain_an_old_workspace() {
    let temporary = tempfile::tempdir().unwrap();
    let paths = DataDir::isolated(temporary.path()).unwrap();
    let settings = axlauncher_storage::Document::Settings.path(temporary.path());
    std::fs::write(settings, br#"{"schema_version":1,"workspace":"elsewhere"}"#).unwrap();
    let loaded = load_startup(paths.clone());
    assert!(loaded.notice.is_none());
    assert_eq!(
        loaded.paths.unwrap().workspace(),
        paths.path(DataPath::Workspace)
    );
}

#[test]
fn reapplying_the_current_portable_root_keeps_its_snapshot() {
    use axlauncher_storage::{Layers, RunMode};

    let temp = tempfile::tempdir().unwrap();
    let current = temp.path().join("portable");
    let global = temp.path().join("global");
    let data = DataDir::from_resolved_roots(
        Layers::new(global.clone(), global.join("user"), current.clone(), None),
        RunMode::Portable,
    )
    .unwrap();
    std::fs::create_dir_all(data.path(DataPath::Profiles)).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let request = DataRootRequest::select(Some(data.clone().into()), current.clone());
    let loaded = futures::executor::block_on(load_data_root(&lifecycle.events(), request)).unwrap();
    assert_eq!(loaded.state.paths.unwrap().0.layers(), data.layers());
    assert!(!current.join(".axolotl/device-users").exists());
}

#[test]
fn data_root_query_reads_the_selected_scope_and_rejects_files() {
    use crate::desktop::settings::{SettingsRequest, ThemeChoice};

    let temporary = tempfile::tempdir().unwrap();
    let selected = temporary.path().join("selected");
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let read = || {
        futures::executor::block_on(load_data_root(
            &events,
            DataRootRequest::Select {
                root: selected.clone(),
            },
        ))
    };

    let snapshot = read().unwrap();
    let scope = snapshot.scope();
    assert_eq!(snapshot.state_version(), None);
    let (state, settings, instances) = snapshot.into_parts();
    let paths = state.paths.unwrap();
    assert_eq!(paths.root(), selected);
    let archive = axlauncher_state::archives::read(paths.archive_root())
        .unwrap()
        .unwrap();
    let registry = std::fs::read_to_string(Document::Archives.path(paths.device_root())).unwrap();
    assert!(registry.contains(&archive.archive_id));
    assert_eq!(instances.len(), 1);
    let commit = futures::executor::block_on(settings.submit(SettingsRequest::Environment {
        theme: Some(ThemeChoice::Light),
        default_game_language: None,
    }))
    .unwrap()
    .unwrap();
    let refreshed = read().unwrap();
    assert_eq!(refreshed.scope(), scope);
    assert_eq!(refreshed.state_version(), commit.state_version());

    let file = tempfile::NamedTempFile::new_in(temporary.path()).unwrap();
    let result = futures::executor::block_on(load_data_root(
        &events,
        DataRootRequest::Select {
            root: file.path().to_owned(),
        },
    ));
    assert!(
        matches!(result, Err(DataRootError::Directory(error)) if error.kind() == io::ErrorKind::NotADirectory)
    );
}

#[test]
fn data_root_query_does_not_accept_a_failed_settings_read() {
    let temporary = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temporary.path()).unwrap();
    let settings = axlauncher_storage::Document::Settings.path(data.layers().archive());
    std::fs::create_dir_all(&settings).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let result = futures::executor::block_on(load_data_root(
        &lifecycle.events(),
        DataRootRequest::Select {
            root: temporary.path().to_owned(),
        },
    ));
    assert!(matches!(result, Err(DataRootError::Settings(_))));
    assert!(settings.is_dir());
}

#[test]
fn network_settings_follow_only_the_accepted_data_root() {
    use crate::desktop::settings::SettingsRequest;
    use crate::host_bootstrap::start;
    use axlauncher_network::DnsResolution;

    let temporary = tempfile::tempdir().unwrap();
    let original = DataDir::isolated(temporary.path().join("original")).unwrap();
    let (startup, lifecycle) = start(Ok(original)).unwrap();
    let original = startup.settings.unwrap();
    let events = lifecycle.events();
    let read = || {
        futures::executor::block_on(load_data_root(
            &events,
            DataRootRequest::Select {
                root: temporary.path().join("other"),
            },
        ))
        .unwrap()
    };
    let (_, other, _) = read().into_parts();
    let submit_doh = |settings: &SettingsClient, enabled| {
        futures::executor::block_on(settings.submit(SettingsRequest::Doh(enabled))).unwrap();
    };

    submit_doh(&other, false);
    let stale = read();
    submit_doh(&other, true);
    assert!(!stale.activate_network_settings(&events));
    submit_doh(&other, false);
    let current = read();
    assert_eq!(axlauncher_worker::dns_resolution(), DnsResolution::Doh);
    assert!(current.activate_network_settings(&events));
    assert_eq!(axlauncher_worker::dns_resolution(), DnsResolution::System);

    submit_doh(&original, false);
    submit_doh(&original, true);
    assert_eq!(axlauncher_worker::dns_resolution(), DnsResolution::System);
    submit_doh(&other, true);
    assert_eq!(axlauncher_worker::dns_resolution(), DnsResolution::Doh);
}

fn observe_startup(paths: std::io::Result<DataDir>) -> (StartupSnapshot, Vec<LifecycleEvent>) {
    let mut lifecycle = DesktopLifecycle::start().unwrap();
    let (sent, received) = mpsc::channel();
    let options = CallbackOptions::new("test-startup", 0, Duration::from_secs(5));
    let _observer = lifecycle
        .events()
        .register(
            EventScope::System,
            Registration::post_hook(options, Stages(sent)),
        )
        .unwrap();
    let startup = initialize(&mut lifecycle, paths);
    let expected = [
        Stage::Config,
        Stage::Secrets,
        Stage::Storage,
        Stage::Identity,
        Stage::Accounts,
        Stage::ContentProviders,
    ];
    let observed = expected.map(|stage| {
        // Boot can still be queued when this test registers its observer.
        let mut event = received.recv_timeout(Duration::from_secs(5)).unwrap();
        if event.stage == Stage::Boot {
            event = received.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        assert_eq!(event.stage, stage);
        event
    });
    (startup, observed.to_vec())
}
