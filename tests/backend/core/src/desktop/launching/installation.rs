// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn a_profile_without_game_files_attempts_install_before_launching() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let game = Game::new("1.21.11").with_loader("fabric", None);
    let profiles = data.path(DataPath::Profiles);
    profile::create(profiles, "Fixture", game).unwrap();
    let discovered = profile::discover(profiles);
    let job = launch_profile(&data, &discovered.instances[0], "Player".into(), None)
        .expect("an unresolved loader can enter the launch flow");
    assert_eq!(job.game_root(), data.game().root());
    assert_eq!(job.version_id(), "1.21.11");
    assert!(job.instance_directory().starts_with(profiles));

    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let directory = job.instance_directory().to_path_buf();
    let attempt = LaunchAttempt::begin(job, &events).unwrap();
    assert!(events.content_tasks().is_running(&directory));
    let failure = attempt
        .run(
            Player::Offline(Session::offline("Player")),
            SettingsSnapshot::download_options(None),
        )
        .unwrap_err();
    assert!(!events.content_tasks().is_running(&directory));
    assert!(
        matches!(failure, LaunchFailure::Failed(reason) if reason.contains("installation worker is unavailable"))
    );
    assert_eq!(events.download_center().snapshot().1.len(), 1);
}
