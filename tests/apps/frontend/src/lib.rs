// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::mpsc;
use std::time::Duration;

use axlauncher_core::desktop::events::LifecycleEvent;
use axlauncher_core::event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, EventScope, PostHook,
    Registration,
};

use super::*;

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
    let (partial, events) = load(Ok(paths));
    assert!(partial.loaded.settings.is_some());
    assert_eq!(partial.instances[0].1.issues.len(), 1);
    assert_eq!(events[0].status, StageStatus::Ready);
    assert_eq!(events[2].status, StageStatus::Partial);
    assert_eq!(events[3].status, StageStatus::Deferred);
    assert_eq!(events[4].status, StageStatus::Deferred);

    let (failed, events) = load(Err(std::io::Error::other("fixture path failure")));
    assert!(failed.loaded.paths.is_none());
    assert_eq!(
        failed.loaded.notice.as_deref(),
        Some("fixture path failure")
    );
    assert_eq!(events[0].status, StageStatus::Failed);
    assert_eq!(events[2].status, StageStatus::Failed);
    assert_eq!(events[3].status, StageStatus::Unavailable);
    assert_eq!(events[4].status, StageStatus::Unavailable);
}

#[test]
fn startup_applies_the_saved_workspace_and_reports_an_invalid_path() {
    use axlauncher_core::state::{SettingsChange, update_settings};

    let temporary = tempfile::tempdir().unwrap();
    let paths = DataDir::isolated(temporary.path()).unwrap();
    let workspace = temporary.path().join("workspace");
    let persist = |workspace| {
        update_settings(temporary.path(), |data| {
            data.apply_change(SettingsChange::Workspace(workspace));
            Ok(())
        })
        .unwrap();
    };
    persist(Some(workspace.clone()));
    let loaded = load_at(paths.clone());
    assert_eq!(loaded.paths.unwrap().path(DataPath::Workspace), workspace);

    let file = tempfile::NamedTempFile::new_in(temporary.path()).unwrap();
    persist(Some(file.path().to_path_buf()));
    let loaded = load_at(paths);
    assert!(
        loaded
            .notice
            .unwrap()
            .contains(&*file.path().to_string_lossy())
    );
    assert_eq!(
        loaded.paths.unwrap().path(DataPath::Workspace),
        temporary.path().join(".axolotl")
    );
}

fn load(paths: std::io::Result<DataDir>) -> (Startup, Vec<LifecycleEvent>) {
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
    let startup = Startup::load_from(paths, &mut lifecycle);
    let expected = [
        Stage::Config,
        Stage::Secrets,
        Stage::Storage,
        Stage::Identity,
        Stage::Accounts,
        Stage::ContentProviders,
    ];
    let observed = expected.map(|stage| {
        // The Boot observation can still be queued when this test registers.
        let mut event = received.recv_timeout(Duration::from_secs(5)).unwrap();
        if event.stage == Stage::Boot {
            event = received.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        assert_eq!(event.stage, stage);
        event
    });
    (startup, observed.to_vec())
}

#[test]
fn app_exit_runs_worker_reaping_before_the_final_log_flush() {
    let (reaped, reaped_rx) = mpsc::channel();
    let reaper = std::thread::spawn(move || reaped.send(()).unwrap());
    let (flushed, flushed_rx) = mpsc::channel();

    finish_app_exit(Some(reaper), move || {
        assert_eq!(reaped_rx.try_recv(), Ok(()));
        flushed.send(()).unwrap();
    });

    assert_eq!(flushed_rx.try_recv(), Ok(()));
}
