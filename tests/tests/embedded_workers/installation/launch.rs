// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_core::desktop::{
    instance_discovery::{discover_root}, instance_model::{InstanceRoot},
    launching::{LaunchAttempt, LaunchFailure, LaunchJob, Player},
};

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn desktop_install_events_follow_success_failure_and_cancellation() {
    let fixture = Fixture::new();
    fixture
        .images
        .configure_for_executable(fixture.source_executable.clone());
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let request = || {
        InstallRequest::new(
            &fixture.data,
            InstallTarget::for_game(&Game::new(MINECRAFT)).unwrap(),
            SettingsSnapshot::download_options(None),
            &events,
        )
        .unwrap()
    };

    assert_failed_creation_is_not_published(&fixture, &events, request());

    let (url, _server) = local_file(false);
    manifest(&fixture.data, &url);
    let successful = request();
    let (observer, terminal, mut observed) = observe_install(&events, &successful);
    let directory = successful
        .install_new_workspace("Fresh workspace instance")
        .unwrap();
    let profile = axlauncher_state::profile::read(&directory)
        .unwrap()
        .unwrap();
    assert_eq!(
        profile.game().unwrap().version_id.as_deref(),
        Some(MINECRAFT)
    );
    assert!(
        fixture
            .data
            .game()
            .version_path(MINECRAFT, VersionPath::ClientJar)
            .is_file()
    );
    assert_install_outcome(&mut observed, InstallOutcome::Ready);
    drop((observer, terminal));
    fs::remove_file(
        fixture
            .data
            .game()
            .version_path(MINECRAFT, VersionPath::ClientJar),
    )
    .unwrap();

    let imported = axlauncher_state::profile::create(
        fixture.data.path(DataPath::Profiles),
        "Existing workspace instance",
        Game::new(MINECRAFT),
    )
    .unwrap();
    assert_launch_repairs_before_starting(&fixture, &events, &imported);
    assert_complete_files_do_not_reinstall(&fixture, &events, &imported);
    assert_cancelled_install(&fixture, &events, request());
    fixture.wait_for_cleanup();
}

fn assert_failed_creation_is_not_published(
    fixture: &Fixture,
    events: &DesktopEvents,
    request: InstallRequest,
) {
    let _lock = fixture.data.game().lock(GameAccess::Launch).unwrap();
    let (_observer, _terminal, mut observed) = observe_install(events, &request);
    assert!(
        request
            .install_new_workspace("Failed creation")
            .unwrap_err()
            .contains("Cannot lock shared game files")
    );
    assert_install_outcome(&mut observed, InstallOutcome::Failed);
    assert!(
        axlauncher_state::profile::discover(fixture.data.path(DataPath::Profiles))
            .instances
            .is_empty()
    );
}

fn assert_launch_repairs_before_starting(
    fixture: &Fixture,
    events: &DesktopEvents,
    directory: &Path,
) {
    let (url, _server) = local_file(false);
    manifest(&fixture.data, &url);
    let before = events.download_center().snapshot().1.len();
    launch_fixture(fixture, events, directory);
    assert_eq!(events.download_center().snapshot().1.len(), before + 1);
    assert!(
        fixture
            .data
            .game()
            .version_path(MINECRAFT, VersionPath::ClientJar)
            .is_file()
    );
    let profile = axlauncher_state::profile::read(directory).unwrap().unwrap();
    assert_eq!(
        profile.game().unwrap().version_id.as_deref(),
        Some(MINECRAFT)
    );
}

fn assert_complete_files_do_not_reinstall(
    fixture: &Fixture,
    events: &DesktopEvents,
    directory: &Path,
) {
    let before = events.download_center().snapshot().1.len();
    launch_fixture(fixture, events, directory);
    assert_eq!(events.download_center().snapshot().1.len(), before);
}

fn launch_fixture(fixture: &Fixture, events: &DesktopEvents, directory: &Path) {
    let discovered = discover_root(&fixture.data, &InstanceRoot::Workspace);
    let entry = discovered
        .instances
        .iter()
        .find(|entry| entry.location().directory() == directory)
        .unwrap();
    let job = LaunchJob::for_instance(&fixture.data, entry, "Fixture".into(), None).unwrap();
    let result = LaunchAttempt::begin(job, events).unwrap().run(
        Player::offline("Fixture"),
        SettingsSnapshot::download_options(None),
    );
    // The synthetic manifest has no main class and cannot start a game.
    assert!(
        matches!(
            result,
            Err(LaunchFailure::Failed(_)
                | LaunchFailure::StartupFailed(_)
                | LaunchFailure::JavaRequired(_))
        ),
        "{result:?}"
    );
}

fn assert_cancelled_install(fixture: &Fixture, events: &DesktopEvents, request: InstallRequest) {
    let (url, stalled) = local_file(true);
    manifest(&fixture.data, &url);
    let center = events.download_center();
    fs::remove_file(
        fixture
            .data
            .game()
            .version_path(MINECRAFT, VersionPath::ClientJar),
    )
    .unwrap();
    let (_observer, _terminal, mut observed) = observe_install(events, &request);
    let result = std::thread::scope(|scope| {
        let installing = scope.spawn(move || request.install(fixture.root.path()));
        stalled.ready.recv_timeout(DEADLINE).unwrap();
        let (_, tasks) = center.snapshot();
        let running = tasks.iter().find(|task| task.cancellable()).unwrap();
        assert!(center.cancel(running.id()));
        installing.join().unwrap()
    });
    assert_eq!(result.unwrap_err(), "Installation cancelled.");
    assert_install_outcome(&mut observed, InstallOutcome::Canceled);
    assert!(
        center.snapshot().1.iter().any(|task| {
            task.state() == axlauncher_core::desktop::downloads::TaskState::Cancelled
        })
    );
    assert!(fixture.data.game().lock(GameAccess::Launch).is_ok());
}
