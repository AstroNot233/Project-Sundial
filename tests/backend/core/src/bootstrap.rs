// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::mpsc;
use std::time::Duration;

use axlauncher_event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, EventScope, PostHook,
    Registration,
};

use crate::desktop::events::LifecycleEvent;

use super::*;
use axlauncher_storage::DataPath;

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
fn startup_applies_the_saved_workspace_and_reports_an_invalid_path() {
    use axlauncher_state::{SettingsChange, update_settings};

    let temporary = tempfile::tempdir().unwrap();
    let paths = DataDir::isolated(temporary.path()).unwrap();
    let workspace = temporary.path().join("workspace");
    let persist = |workspace| {
        update_settings(&DataDir::isolated(temporary.path()).unwrap(), |data| {
            data.apply_change(SettingsChange::Workspace(workspace));
        })
        .unwrap();
    };
    persist(Some(workspace.clone()));
    let loaded = load_startup(paths.clone());
    assert_eq!(loaded.paths.unwrap().workspace(), workspace);

    let file = tempfile::NamedTempFile::new_in(temporary.path()).unwrap();
    persist(Some(file.path().to_path_buf()));
    let loaded = load_startup(paths);
    assert!(
        loaded
            .notice
            .unwrap()
            .contains(&*file.path().to_string_lossy())
    );
    assert_eq!(
        loaded.paths.unwrap().workspace(),
        temporary.path().join(".axolotl")
    );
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
                previous: None,
                root: selected.clone(),
            },
        ))
    };

    let snapshot = read().unwrap();
    let scope = snapshot.scope();
    assert_eq!(snapshot.state_version(), None);
    let (state, settings, instances) = snapshot.into_parts();
    assert_eq!(state.paths.unwrap().identity(), selected);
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
            previous: None,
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
    let settings = DataDir::isolated(temporary.path())
        .unwrap()
        .document(axlauncher_storage::Document::Settings);
    std::fs::create_dir(&settings).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let result = futures::executor::block_on(load_data_root(
        &lifecycle.events(),
        DataRootRequest::Select {
            previous: None,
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
                previous: None,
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
