// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::desktop::settings::SettingsSnapshot;
use axlauncher_storage::{RunMode, WorkspaceAccess, lock_workspace};

fn install_key(game: &Game) -> Option<String> {
    InstallTarget::for_game(game).map(|target| target.key())
}

#[test]
fn installation_keys_follow_the_profile_not_its_resolved_version() {
    let game = Game::new("1.21.11");
    assert_eq!(install_key(&game).as_deref(), Some("1.21.11"));
    assert_eq!(
        install_key(&game.clone().with_loader(" VANILLA ", None)).as_deref(),
        Some("1.21.11")
    );
    assert_eq!(
        install_key(
            &game
                .clone()
                .with_loader(" FaBrIc ", Some(" 0.18.0 ".into()))
        )
        .as_deref(),
        Some("1.21.11:fabric:0.18.0")
    );
    assert_eq!(
        install_key(&game.clone().with_loader("fabric", Some(" ".into()))).as_deref(),
        Some("1.21.11:fabric")
    );
    assert!(install_key(&game.clone().with_loader("optifine", None)).is_none());
    assert!(install_key(&game.with_loader("unknown", None)).is_none());
}

fn installed_data(root: &Path) -> DataDir {
    DataDir::from_resolved_roots(
        RunMode::Installed,
        root.to_owned(),
        root.join(".axolotl"),
        root.join("cache"),
        root.join("tmp"),
    )
    .unwrap()
}

#[test]
fn stale_installation_cannot_open_the_old_workspace() {
    let root = tempfile::tempdir().unwrap();
    let data = installed_data(root.path());
    axlauncher_state::locations::update_locations(&data, |locations| {
        locations.set_workspace(Some(root.path().join("new workspace")));
        Ok(())
    })
    .unwrap();
    let lifecycle = crate::desktop::events::DesktopLifecycle::start().unwrap();
    let request = InstallRequest::new(
        &data,
        InstallTarget::for_game(&Game::new("1.21.11")).unwrap(),
        SettingsSnapshot::download_options(None),
        &lifecycle.events(),
    )
    .unwrap();
    let result = request.install(data.path(DataPath::Profiles));
    assert!(result.unwrap_err().contains("The workspace has changed"));
    assert!(!data.path(DataPath::Workspace).exists());
}

#[test]
fn an_installation_excludes_relocation_through_finalization() {
    let root = tempfile::tempdir().unwrap();
    let data = installed_data(root.path());
    let lifecycle = crate::desktop::events::DesktopLifecycle::start().unwrap();
    let request = InstallRequest::new(
        &data,
        InstallTarget::for_game(&Game::new("1.21.11")).unwrap(),
        SettingsSnapshot::download_options(None),
        &lifecycle.events(),
    )
    .unwrap();
    let relocate = || lock_workspace(&data, WorkspaceAccess::Relocate);
    let result = request.run(
        InstallPurpose::Profile,
        |_| {},
        |_| {
            assert!(relocate().is_err());
            Err("fixture stops before spawning a worker".into())
        },
        |installed, _| {
            assert!(relocate().is_err());
            installed
        },
    );
    assert_eq!(
        result.unwrap_err(),
        "fixture stops before spawning a worker"
    );
    assert!(relocate().is_ok());
}

#[test]
fn desktop_does_not_fall_back_to_in_process_installation() {
    use std::sync::mpsc;
    use std::time::Duration;

    use axlauncher_event::{
        CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, PostHook, Registration,
    };

    struct Terminal(mpsc::Sender<InstallOutcome>);

    impl PostHook<InstallTerminal> for Terminal {
        async fn after(
            &self,
            event: &EventEnvelope<InstallTerminal>,
            _: DispatchOutcome,
        ) -> Result<(), CallbackError> {
            self.0.send(event.payload().outcome()).unwrap();
            Ok(())
        }
    }

    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path()).unwrap();
    let target = InstallTarget::for_game(&Game::new("1.21.11")).unwrap();
    let lifecycle = crate::desktop::events::DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let request = InstallRequest::new(
        &data,
        target,
        SettingsSnapshot::download_options(None),
        &events,
    )
    .unwrap();
    let (sent, received) = mpsc::channel();
    let _terminal = events
        .register_event(
            request.terminal_id(),
            Registration::post_hook(
                CallbackOptions::new("install-outcome-test", 0, Duration::from_secs(5)),
                Terminal(sent),
            ),
        )
        .unwrap();
    let error = request.install(temp.path()).unwrap_err();
    assert!(error.contains("installation worker is unavailable"));
    assert_eq!(
        received.recv_timeout(Duration::from_secs(5)).unwrap(),
        InstallOutcome::Failed
    );
}

#[test]
fn a_loader_is_complete_only_after_its_version_is_recorded() {
    let temporary = tempfile::tempdir().unwrap();
    let directory = profile::create(temporary.path(), "Fixture", Game::new("1.21.11")).unwrap();
    let version = "fabric-loader-example";
    assert_eq!(
        persist_loader_result(&directory, Ok(version.to_owned())).unwrap(),
        version
    );
    assert_eq!(
        profile::read(&directory)
            .unwrap()
            .unwrap()
            .game()
            .unwrap()
            .effective_version(),
        Some(version)
    );
    assert!(persist_loader_result(&directory, Err("installer failed".into())).is_err());
    let saved = profile::read(&directory).unwrap().unwrap();
    assert_eq!(saved.game().unwrap().effective_version(), Some(version));
    assert_eq!(saved.install.status, profile::InstallStatus::Failed);

    let missing = temporary.path().join("removed");
    assert!(persist_loader_result(&missing, Ok(version.to_owned())).is_err());
    assert!(!missing.exists());
}
