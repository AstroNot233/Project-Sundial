// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::memory::{MaximumHeap, MemoryAllocation};
use axlauncher_state::profile::{
    self, DiscoveredProfile, Game, InstallStatus, Profile, StagedProfile,
};
use axlauncher_storage::GameLayout;
use axlauncher_storage::{DataPath, Directory, Document, GameDir, ManagedFile, VersionPath};

use super::*;
use crate::desktop::accounts::AccountKey;
use crate::desktop::events::DesktopLifecycle;
use crate::desktop::settings::SettingsSnapshot;

fn launch_profile(
    data: &DataDir,
    profile: &DiscoveredProfile,
    player: String,
    settings: Option<&SettingsSnapshot>,
) -> Option<LaunchJob> {
    let instance = Instance::workspace(data, profile.clone())?;
    LaunchJob::for_instance(data, &instance, player, settings)
}

fn profile_id(job: &LaunchJob) -> &str {
    let JavaPreference::Profile(id) = &job.preference else {
        panic!("expected a workspace profile");
    };
    id
}

#[test]
fn a_saved_offline_player_does_not_bypass_account_resolution() {
    use std::{sync::mpsc, time::Duration};

    use axlauncher_event::{
        CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, EventScope, PostHook,
        Registration,
    };

    use crate::desktop::accounts::{AccountId, LaunchAccountSettled, LauncherId};

    struct Settled(mpsc::Sender<LaunchAccountSettled>);

    impl PostHook<LaunchAccountSettled> for Settled {
        async fn after(
            &self,
            event: &EventEnvelope<LaunchAccountSettled>,
            _: DispatchOutcome,
        ) -> Result<(), CallbackError> {
            self.0.send(*event.payload()).unwrap();
            Ok(())
        }
    }

    let root = tempfile::tempdir().unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let deadline = Duration::from_secs(5);
    let (sent, received) = mpsc::channel();
    let events = lifecycle.events();
    let _observer = events
        .register(
            EventScope::System,
            Registration::post_hook(
                CallbackOptions::new("launch-account-test", 0, deadline),
                Settled(sent),
            ),
        )
        .unwrap();
    let service = crate::desktop::accounts::for_root(
        DataDir::isolated(root.path()).unwrap(),
        &lifecycle.events(),
    );
    let key = AccountKey::new(
        LauncherId::new("ac623055-ddf7-4b0c-bf84-add27126654f".parse().unwrap()),
        AccountId::Offline("b50ad385-829d-3141-a216-7e7d7539ba7f".parse().unwrap()),
    );
    let player = Player::Saved {
        service: Arc::clone(&service),
        key,
        fallen_proxy: None,
    };
    let session = on_worker(resolve_session(
        player,
        SettingsSnapshot::download_options(None),
    ))
    .unwrap();
    assert!(
        matches!(session, Err(LaunchFailure::Failed(error)) if error == "The embedded account worker is unavailable.")
    );
    assert_eq!(
        received.recv_timeout(deadline).unwrap().session(),
        service.session()
    );
    assert!(received.try_recv().is_err());
}

#[test]
fn launcher_language_does_not_change_minecraft_language() {
    let mut settings = SettingsSnapshot::default();
    assert_eq!(preferred_game_language(Some(&settings)), "en_us");

    settings
        .data_mut()
        .apply_change(axlauncher_state::SettingsChange::LauncherLanguage(
            axlauncher_state::LauncherLanguage::SimplifiedChinese,
        ));
    assert_eq!(preferred_game_language(Some(&settings)), "en_us");

    settings
        .data_mut()
        .apply_change(axlauncher_state::SettingsChange::DefaultGameLanguage(
            "ja_jp".into(),
        ));
    assert_eq!(preferred_game_language(Some(&settings)), "ja_jp");
}

#[test]
fn a_launch_job_retains_the_directory_snapshot_used_for_installation() {
    let root = tempfile::tempdir().unwrap();
    let mut paths = DataDir::isolated(root.path()).unwrap();
    let installed_workspace = root.path().join("first-workspace");
    paths
        .set_directory(Directory::Workspace, Some(&installed_workspace))
        .unwrap();
    let profiles = paths.path(DataPath::Profiles);
    profile::create(profiles, "Fixture", Game::new("1.21.11")).unwrap();
    let discovered = profile::discover(profiles);
    let entry = &discovered.instances[0];
    let job = launch_profile(&paths, entry, "Player".into(), None).unwrap();
    let hash = "a9993e364706816aba3e25717850c26c9cd0d89d";
    let expected = installed_workspace
        .join("meta/minecraft-natives")
        .join(format!("{hash}.jar"));

    paths
        .set_directory(
            Directory::Workspace,
            Some(&root.path().join("second-workspace")),
        )
        .unwrap();

    assert_eq!(
        job.request
            .game_root
            .native_classifier_archive(Path::new("native.jar"), Some(hash)),
        expected
    );
    assert_ne!(&job.request.game_root, paths.game());
}

#[test]
fn a_converted_profile_keeps_its_isolated_runtime_after_publication() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instances = data.path(DataPath::Profiles);
    let staged = StagedProfile::new(instances).unwrap();
    let game = Game::new("1.20.1").with_isolated_runtime();
    let version = "axolotl-converted";
    let runtime = GameDir::new(
        ManagedFile::InstanceRuntime.path(staged.directory()),
        GameLayout::Axolotl,
    );
    std::fs::create_dir(runtime.root()).unwrap();
    std::fs::write(runtime.root().join("kept"), b"converted files").unwrap();
    assert!(profile::discover(instances).instances.is_empty());

    let directory = staged
        .publish_installed(Profile::new("Converted", Some(game)), version, None)
        .unwrap();
    let discovered = profile::discover(instances);
    let entry = &discovered.instances[0];
    let job = launch_profile(&data, entry, "Player".into(), None).unwrap();
    assert_eq!(entry.profile.install.status, InstallStatus::Ready);
    assert_eq!(job.version_id(), version);
    assert_eq!(
        job.game_root(),
        GameDir::new(
            ManagedFile::InstanceRuntime.path(&directory),
            GameLayout::Axolotl
        )
        .root()
    );
    assert_eq!(
        std::fs::read(job.game_root().join("kept")).unwrap(),
        b"converted files"
    );
    assert!(super::super::installation::install_key(entry.profile.game().unwrap()).is_none());
}

#[test]
fn a_profile_without_game_files_needs_install_and_starts_nothing() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let game = Game::new("1.21.11");
    let profiles = data.path(DataPath::Profiles);
    profile::create(profiles, "Fixture", game).unwrap();
    let discovered = profile::discover(profiles);
    let job = launch_profile(&data, &discovered.instances[0], "Player".into(), None)
        .expect("vanilla profile has a version");
    assert_eq!(job.game_root(), data.game().root());
    assert_eq!(job.version_id(), "1.21.11");
    assert!(job.instance_directory().starts_with(profiles));

    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let directory = job.instance_directory().to_path_buf();
    let attempt = job.begin(&events).unwrap();
    assert!(events.content_tasks().is_running(&directory));
    let failure = attempt
        .run(
            Player::Offline(Session::offline("Player")),
            SettingsSnapshot::download_options(None),
        )
        .unwrap_err();
    assert!(!events.content_tasks().is_running(&directory));
    assert!(
        matches!(failure, LaunchFailure::NeedsInstall(reason) if reason.starts_with("Install game files to continue."))
    );
}

#[test]
fn cancelling_before_the_child_starts_keeps_one_canceled_terminal() {
    use std::sync::mpsc;
    use std::time::Duration;

    use axlauncher_event::{
        CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, PostHook, Registration,
    };

    struct Terminal(mpsc::Sender<LaunchTerminal>);

    impl PostHook<LaunchTerminal> for Terminal {
        async fn after(
            &self,
            event: &EventEnvelope<LaunchTerminal>,
            _: DispatchOutcome,
        ) -> Result<(), CallbackError> {
            self.0.send(event.payload().clone()).unwrap();
            Ok(())
        }
    }

    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let job = java_profile_job(&data);
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let attempt = job.begin(&events).unwrap();
    let (sent, received) = mpsc::channel();
    let _terminal = events
        .register(
            EventScope::System,
            Registration::post_hook(
                CallbackOptions::new("launch-cancel-test", 0, Duration::from_secs(5)),
                Terminal(sent),
            ),
        )
        .unwrap();
    let cancellation = LaunchCancellation::default();
    cancellation.cancel();
    let failure = attempt
        .with_cancellation(cancellation)
        .run(
            Player::Offline(Session::offline("Player")),
            SettingsSnapshot::download_options(None),
        )
        .unwrap_err();
    assert!(matches!(failure, LaunchFailure::Canceled));
    let terminal = received.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(terminal.outcome(), LaunchOutcome::Canceled);
    assert!(received.try_recv().is_err());
}

#[test]
fn a_profile_override_takes_precedence_even_with_a_different_java_major() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let job = java_profile_job(&data);
    let id = profile_id(&job);
    let selected = java::test_runtime(&root.path().join("selected"), 43);
    let automatic = java::test_runtime(&root.path().join("automatic"), 42);
    java::add(&data, &automatic).unwrap();
    java::add(&data, &selected).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    java::set_profile_preference(&data, &events, id, Some(&selected)).unwrap();
    assert_selected_java(&job, &selected);

    java::set_profile_preference(&data, &events, id, None).unwrap();
    assert_selected_java(&job, &automatic);
}

#[test]
fn a_missing_profile_java_uses_automatic_selection_until_it_returns() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let job = java_profile_job(&data);
    let home = root.path().join("chosen");
    let chosen = java::test_runtime(&home, 42);
    let fallback = java::test_runtime(&root.path().join("fallback"), 42);
    java::add(&data, &fallback).unwrap();
    java::add(&data, &chosen).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    java::set_profile_preference(&data, &lifecycle.events(), profile_id(&job), Some(&chosen))
        .unwrap();
    std::fs::remove_file(&chosen).unwrap();

    assert_selected_java(&job, &fallback);

    java::test_runtime(&home, 42);
    assert_selected_java(&job, &chosen);
}

#[test]
fn an_unreadable_java_catalog_is_reported_and_preserved() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let job = java_profile_job(&data);
    let catalog = data.document(Document::JavaCatalog);
    std::fs::create_dir_all(catalog.parent().unwrap()).unwrap();
    let contents = b"{broken";
    std::fs::write(&catalog, contents).unwrap();

    assert!(matches!(
        job.inspect(),
        Err(FlowError::JavaConfiguration { .. })
    ));
    assert!(matches!(
        job.preview(&Session::offline("Player")),
        Err(FlowError::JavaConfiguration { .. })
    ));
    assert_eq!(std::fs::read(catalog).unwrap(), contents);
}

#[test]
fn desktop_preview_applies_profile_then_manifest_heap_settings() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let fixture = java_profile_job(&data);
    let runtime = java::test_runtime(&root.path().join("runtime-fixture"), 42);
    java::add(&data, &runtime).unwrap();
    let mut settings = SettingsSnapshot::default();
    assert!(settings.data_mut().replace_memory_if_current(
        MemoryAllocation::Automatic,
        MemoryAllocation::Manual(MaximumHeap::new(4096).unwrap()),
    ));
    let preview = || {
        let discovered = profile::discover(data.path(DataPath::Profiles));
        let job = launch_profile(
            &data,
            &discovered.instances[0],
            "Player".into(),
            Some(&settings),
        )
        .unwrap();
        let command = job.preview(&Session::offline("Player")).unwrap();
        command
            .args
            .into_iter()
            .filter(|arg| arg.starts_with("-Xms") || arg.starts_with("-Xmx"))
            .collect::<Vec<_>>()
    };

    assert_eq!(preview(), ["-Xmx4096m"]);
    let heap = MaximumHeap::new(6144).unwrap();
    set_profile_heap(&fixture, None, Some(heap));
    assert_eq!(preview(), ["-Xmx6144m"]);
    let release = runtime.parent().unwrap().parent().unwrap().join("release");
    std::fs::write(&release, "JAVA_VERSION=\"42.0.1\"\nOS_ARCH=\"i686\"\n").unwrap();
    assert_eq!(preview(), ["-Xmx1024m"]);
    assert_eq!(
        profile::read(fixture.instance_directory())
            .unwrap()
            .unwrap()
            .memory(),
        Some(heap)
    );
    set_profile_heap(&fixture, Some(heap), None);
    std::fs::write(release, "JAVA_VERSION=\"42.0.1\"\nOS_ARCH=\"x86_64\"\n").unwrap();
    assert_eq!(preview(), ["-Xmx4096m"]);
    std::fs::write(
        data.game()
            .version_path(fixture.version_id(), VersionPath::Document),
        r#"{"id":"1.21.11","javaVersion":{"majorVersion":42},"arguments":{"jvm":["-Xmx512m"]}}"#,
    )
    .unwrap();
    assert_eq!(preview(), ["-Xmx512m"]);
}

fn set_profile_heap(job: &LaunchJob, expected: Option<MaximumHeap>, memory: Option<MaximumHeap>) {
    profile::set_memory_if_current(
        job.instance_directory(),
        profile_id(job),
        expected,
        memory,
        || true,
    )
    .unwrap();
}

#[test]
fn an_optifine_only_profile_uses_the_version_workload() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let game = Game::new("1.21.11").with_loader("OptiFine", None);
    let instances = data.path(DataPath::Profiles);
    let directory = profile::create(instances, "OptiFine", game).unwrap();
    profile::mark_installed(&directory, "optifine-test").unwrap();
    let profiles = profile::discover(instances);
    let job = launch_profile(&data, &profiles.instances[0], "Player".into(), None).unwrap();
    assert!(matches!(
        job.configured_launch().unwrap().1.heap,
        Some(HeapPolicy::Automatic { enabled_mods: None })
    ));
}

#[test]
fn an_automatic_job_rescans_enabled_mods_for_each_launch_request() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let game = Game::new("1.21.11").with_loader("fabric", None);
    let instances = data.path(DataPath::Profiles);
    let directory = profile::create(instances, "Modded", game).unwrap();
    profile::mark_installed(&directory, "fabric-test").unwrap();
    let profiles = profile::discover(instances);
    let job = launch_profile(&data, &profiles.instances[0], "Player".into(), None).unwrap();
    assert!(matches!(
        job.configured_launch().unwrap().1.heap,
        Some(HeapPolicy::Automatic {
            enabled_mods: Some(0)
        })
    ));

    let mods = directory.join("mods");
    std::fs::create_dir(&mods).unwrap();
    std::fs::write(mods.join("enabled.jar"), b"mod").unwrap();
    std::fs::write(mods.join("disabled.jar.disabled"), b"mod").unwrap();
    assert!(matches!(
        job.configured_launch().unwrap().1.heap,
        Some(HeapPolicy::Automatic {
            enabled_mods: Some(1)
        })
    ));
}

fn java_profile_job(data: &DataDir) -> LaunchJob {
    let version = "1.21.11";
    let instances = data.path(DataPath::Profiles);
    profile::create(instances, "Fixture", Game::new(version)).unwrap();
    let profiles = profile::discover(instances);
    let manifest = data.game().version_path(version, VersionPath::Document);
    std::fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    std::fs::write(
        manifest,
        r#"{"id":"1.21.11","javaVersion":{"majorVersion":42}}"#,
    )
    .unwrap();
    std::fs::write(
        data.game().version_path(version, VersionPath::ClientJar),
        b"client",
    )
    .unwrap();
    launch_profile(data, &profiles.instances[0], "Player".into(), None).unwrap()
}

fn assert_selected_java(job: &LaunchJob, expected: &Path) {
    use axlauncher_launch::JavaRuntime;

    let inspection = job.inspect().unwrap();
    let executable = inspection.java().unwrap();
    assert_eq!(
        JavaRuntime::inspect(executable).unwrap(),
        JavaRuntime::inspect(expected).unwrap()
    );
    let command = job.preview(&Session::offline("Player")).unwrap();
    assert_eq!(Path::new(&command.program), executable);
}
