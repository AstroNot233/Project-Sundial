// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn an_installed_game_with_missing_java_admits_runtime_preparation() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let job = java_profile_job(&data);
    let manifest = data
        .game()
        .version_path(job.version_id(), VersionPath::Document);
    std::fs::write(manifest, r#"{"id":"1.21.11","javaVersion":{"majorVersion":42},"downloads":{"client":{"url":"https://example.invalid/client.jar","size":6}}}"#).unwrap();
    job.check_files().unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let attempt = LaunchAttempt::begin(job, &events).unwrap();
    let result = attempt.run(
        Player::offline("Player"),
        SettingsSnapshot::download_options(None),
    );
    assert!(
        matches!(result, Err(LaunchFailure::Failed(reason)) if reason.contains("embedded installation worker"))
    );
    let (_, tasks) = events.download_center().snapshot();
    assert!(tasks.iter().any(|task| task.kind()
        == crate::desktop::downloads::DownloadTaskKind::Install {
            purpose: crate::desktop::downloads::InstallPurpose::JavaRuntime,
        }));
}
