use axlauncher_core::desktop::settings::SettingsSnapshot;
use axlauncher_core::desktop::{
    bootstrap::load_startup_with_events,
    events::{DesktopEvents, DesktopLifecycle},
    instance_settings::{self, EditCancellation, EditError, InstanceTarget},
    java,
    launching::{LaunchAttempt, LaunchEvent, LaunchFailure, LaunchJob, LaunchState, Player},
    settings::SettingsClient,
};
use axlauncher_domain::memory::{MaximumHeap, MemoryAllocation};
use axlauncher_launch::plan::Session;
use axlauncher_state::{self as state, profile};
use axlauncher_storage::DirectoryDocument;
use axlauncher_storage::VersionPath;
use axlauncher_worker::instance_settings::{
    Edit, GlobalHeap, InstanceHeap, InvalidEdit, Reply, ValidatedEdit,
};

use super::*;

#[path = "settings/global_heap.rs"]
mod global_heap;

fn allocation(mib: u32) -> MemoryAllocation {
    MemoryAllocation::Manual(MaximumHeap::new(mib).unwrap())
}

fn original(fixture: &Fixture) -> InstanceTarget {
    let profiles = fixture.data.path(DataPath::Profiles);
    profile::create(profiles, "Fixture", profile::Game::new("1.21.11")).unwrap();
    target(&fixture.data)
}

fn target(data: &DataDir) -> InstanceTarget {
    InstanceTarget::new(
        &profile::discover(data.path(DataPath::Profiles)).instances[0],
        data,
    )
}

fn instance_memory(data: &DataDir) -> Option<MaximumHeap> {
    profile::read(target(data).directory())
        .unwrap()
        .unwrap()
        .memory()
}

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn packaged_settings_edits_preserve_scope_and_do_not_affect_launch() {
    let fixture = Fixture::new();
    fixture.images.configure();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let instance = original(&fixture);
    startup_inspection_preview_and_offline_launch_do_not_start_settings(
        &fixture, &instance, &events,
    );
    settings_worker_failure_does_not_write_and_retry_respects_overridden_roots(
        &fixture, &instance, &events,
    );
    let (_, client) = load_startup_with_events(fixture.data.clone(), &events);
    let client = client.unwrap();
    global_heap::assert_shared_settings_lane(&fixture, &client);
    global_heap::assert_no_op_and_rejections_leave_the_document_unchanged(&fixture, &client);
    fixture.wait_for_cleanup();
    settings_edits_keep_inheritance_explicit_and_rename_in_place(
        &fixture, &instance, &events, &client,
    );
    rename_with_folder(&fixture, &events);
    Images::begin_shutdown().reap();
}

fn rename_with_folder(fixture: &Fixture, events: &DesktopEvents) {
    let current = target(&fixture.data);
    let folder = profile::ProfileFolderName::new("Renamed").unwrap();
    let destination = instance_settings::rename_with_folder(
        &fixture.data,
        events,
        &current,
        " Renamed ",
        &folder,
        &EditCancellation::default(),
    )
    .unwrap();
    assert_eq!(
        destination,
        fixture.data.path(DataPath::Profiles).join("Renamed")
    );
    assert!(!current.directory().exists());
    let renamed = target(&fixture.data);
    assert_eq!(renamed.id(), current.id());
    assert_eq!(name(&renamed), "Renamed");
}

fn settings_edits_keep_inheritance_explicit_and_rename_in_place(
    fixture: &Fixture,
    instance: &InstanceTarget,
    events: &DesktopEvents,
    client: &SettingsClient,
) {
    let marker = DirectoryDocument::Profile.path(instance.directory());
    let original = fs::read(&marker).unwrap();
    assert!(!fixture.has_extracted_libraries());
    for (baseline, choice, expected) in [
        (
            MemoryAllocation::Automatic,
            GlobalHeap::ManualMib(16),
            allocation(16),
        ),
        (
            allocation(16),
            GlobalHeap::ManualMib(2048),
            allocation(2048),
        ),
    ] {
        let (pending, _) = client.submit_global_heap(baseline, choice);
        let saved = run(pending).unwrap().unwrap();
        assert_eq!(saved.payload().snapshot().memory(), expected);
        assert_eq!(fs::read(&marker).unwrap(), original);
    }
    assert_eq!(
        state::load_settings(&fixture.data).unwrap().data.memory(),
        allocation(2048)
    );
    instance_settings::set_instance_heap(
        &fixture.data,
        events,
        instance,
        InstanceHeap::ManualMib(2048),
        &EditCancellation::default(),
    )
    .unwrap();
    let (pending, _) = client.submit_global_heap(allocation(2048), GlobalHeap::ManualMib(4096));
    run(pending).unwrap().unwrap();
    assert_eq!(instance_memory(&fixture.data), MaximumHeap::new(2048));
    reset_and_rename(fixture, instance.directory(), events);
    fixture.wait_for_cleanup();
}

fn reset_and_rename(fixture: &Fixture, directory: &Path, events: &DesktopEvents) {
    let current = target(&fixture.data);
    instance_settings::set_instance_heap(
        &fixture.data,
        events,
        &current,
        InstanceHeap::Inherit,
        &EditCancellation::default(),
    )
    .unwrap();
    assert!(instance_memory(&fixture.data).is_none());
    assert!(
        serde_json::from_slice::<serde_json::Value>(
            &fs::read(DirectoryDocument::Profile.path(directory)).unwrap()
        )
        .unwrap()
        .get("memory")
        .is_none()
    );
    let renamed = instance_settings::rename(
        &fixture.data,
        events,
        &current,
        "  New / 雪  ",
        &EditCancellation::default(),
    )
    .unwrap();
    assert_eq!(renamed.id(), current.id());
    assert_eq!(renamed.instance.name, "New / 雪");
    assert_eq!(target(&fixture.data).directory(), directory);
}

fn settings_worker_failure_does_not_write_and_retry_respects_overridden_roots(
    fixture: &Fixture,
    baseline: &InstanceTarget,
    events: &DesktopEvents,
) {
    let workspace = fixture.root.path().join("custom workspace");

    let other = DataDir::from_resolved_roots(
        fixture.data.mode(),
        fixture.root.path().join("second root"),
        workspace,
        fixture.root.path().join("custom cache"),
        fixture.data.path(DataPath::Temp).to_owned(),
    )
    .unwrap();
    profile::create(
        other.path(DataPath::Profiles),
        "Other",
        profile::Game::new("1.21.11"),
    )
    .unwrap();
    let instance = target(&other);
    let marker = DirectoryDocument::Profile.path(instance.directory());
    let original = fs::read(&marker).unwrap();
    let blocker = other.path(DataPath::Cache).join("workers");
    fs::create_dir_all(other.path(DataPath::Cache)).unwrap();
    fs::write(&blocker, "no scratch here").unwrap();
    let result = instance_settings::rename(
        &other,
        events,
        &instance,
        "Changed",
        &EditCancellation::default(),
    );
    assert!(matches!(result, Err(EditError::Worker(_))));
    assert_eq!(fs::read(&marker).unwrap(), original);
    fs::remove_file(&blocker).unwrap();
    invalid_edits_leave_the_marker_alone(&other, events, &instance, &blocker, &marker, &original);
    instance_settings::rename(
        &other,
        events,
        &instance,
        "Changed",
        &EditCancellation::default(),
    )
    .unwrap();
    assert_eq!(name(&instance), "Changed");
    assert_eq!(name(baseline), "Fixture");
    assert!(!fixture.data.path(DataPath::Cache).join("workers").exists());
    let deadline = Instant::now() + DEADLINE;
    while fs::read_dir(&blocker).unwrap().count() != 0 {
        assert!(
            Instant::now() < deadline,
            "overridden cache was not cleaned up"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn name(instance: &InstanceTarget) -> String {
    profile::read(instance.directory())
        .unwrap()
        .unwrap()
        .instance
        .name
}

fn invalid_edits_leave_the_marker_alone(
    data: &DataDir,
    events: &DesktopEvents,
    instance: &InstanceTarget,
    scratch: &Path,
    marker: &Path,
    original: &[u8],
) {
    let cancel = EditCancellation::default();
    cancel.cancel();
    assert!(instance_settings::rename(data, events, instance, "Cancelled", &cancel).is_err());
    assert!(!scratch.exists());
    let invalid_heap = instance_settings::set_instance_heap(
        data,
        events,
        instance,
        InstanceHeap::ManualMib(15),
        &EditCancellation::default(),
    );
    assert!(
        matches!(invalid_heap, Err(EditError::InvalidHeap)),
        "{invalid_heap:?}"
    );
    let invalid_name = instance_settings::rename(
        data,
        events,
        instance,
        "bad\nname",
        &EditCancellation::default(),
    );
    assert!(
        matches!(invalid_name, Err(EditError::InvalidName)),
        "{invalid_name:?}"
    );
    assert_eq!(fs::read(marker).unwrap(), original);
}

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn settings_worker_is_lazy_shared_while_busy_and_reaped_after_use() {
    let fixture = Fixture::new();
    let settings = Service::<Reply>::for_executable(
        WorkerKind::InstanceSettings,
        fixture.images.instance_settings,
        fixture.executable.clone(),
    );
    assert!(settings.running_id().is_none());
    assert!(!fixture.has_extracted_libraries());
    let hold = settings.hold();
    let mut first = settings
        .request(&fixture.data, Edit::Rename(" First ".into()))
        .unwrap();
    let pid = settings.running_id().unwrap();
    assert!(fixture.has_extracted_libraries());
    let mut other = settings
        .request(&fixture.data, Edit::InstanceHeap(InstanceHeap::Inherit))
        .unwrap();
    assert_eq!(settings.running_id(), Some(pid));
    run(async {
        assert!(matches!(
            first.next().await,
            Some(Event::Reply(Reply::Validated(ValidatedEdit::Rename(name)))) if name == "First"
        ));
        assert!(matches!(
            other.next().await,
            Some(Event::Reply(Reply::Validated(ValidatedEdit::InstanceHeap(
                None
            ))))
        ));
        finish(&mut first).await.unwrap();
        finish(&mut other).await.unwrap();
    });
    drop(hold);
    fixture.wait_for_cleanup();
    assert!(settings.running_id().is_none());
    let mut retry = settings
        .request(&fixture.data, Edit::GlobalHeap(GlobalHeap::ManualMib(15)))
        .unwrap();
    run(async {
        assert!(matches!(
            retry.next().await,
            Some(Event::Reply(Reply::Rejected(InvalidEdit::InvalidHeap)))
        ));
        finish(&mut retry).await.unwrap();
    });
    fixture.wait_for_cleanup();
}

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn mismatched_settings_image_is_refused_without_a_write() {
    let fixture = Fixture::new();
    let wrong = Images::new(b"", b"", b"", b"not the embedded settings image", b"", b"");
    let settings = Service::<Reply>::for_executable(
        WorkerKind::InstanceSettings,
        wrong.instance_settings,
        fixture.executable.clone(),
    );
    let error = settings
        .request(&fixture.data, Edit::Rename("Not applied".into()))
        .err()
        .unwrap();
    assert!(error.contains("worker library does not match the embedded image"));
    assert!(!fixture.data.document(Document::Settings).exists());
    fixture.wait_for_cleanup();
}

fn startup_inspection_preview_and_offline_launch_do_not_start_settings(
    fixture: &Fixture,
    instance: &InstanceTarget,
    events: &DesktopEvents,
) {
    let settings = SettingsClient::load(&fixture.data).unwrap();
    let game = fixture.data.game();
    let manifest = game.version_path("1.21.11", VersionPath::Document);
    fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    fs::write(
        &manifest,
        r#"{
            "id":"1.21.11",
            "mainClass":"Fixture",
            "javaVersion":{"majorVersion":42},
            "downloads":{"client":{"size":6,"url":"https://example.invalid/client.jar"}}
        }"#,
    )
    .unwrap();
    fs::write(
        game.version_path("1.21.11", VersionPath::ClientJar),
        b"client",
    )
    .unwrap();
    register_fixture_runtime(fixture);
    let profiles = axlauncher_core::desktop::instance_model::discover_root(
        &fixture.data,
        &axlauncher_core::desktop::instance_model::InstanceRoot::Workspace,
    );
    let job = LaunchJob::for_instance(
        &fixture.data,
        &profiles.instances[0],
        "Player".into(),
        Some(&settings),
    )
    .unwrap();
    assert_eq!(job.instance_directory(), instance.directory());
    assert!(job.inspect().unwrap().java().is_some());
    let session = Session::offline("Player");
    assert!(job.preview(&session).is_ok());
    assert_launch_starts(job, session, events);
    assert!(!fixture.data.path(DataPath::Cache).join("workers").exists());
}

fn register_fixture_runtime(fixture: &Fixture) {
    let home = fixture.root.path().join("fixture runtime");
    let bin = home.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let executable = bin.join(if cfg!(windows) { "java.exe" } else { "java" });
    fs::copy(std::env::current_exe().unwrap(), &executable).unwrap();
    fs::write(home.join("release"), "JAVA_VERSION=\"42.0.1\"\n").unwrap();
    java::add(&fixture.data, &executable).unwrap();
}

fn assert_launch_starts(job: LaunchJob, session: Session, events: &DesktopEvents) {
    use axlauncher_event::{
        CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, PostHook, Registration,
    };

    struct Running(std::sync::mpsc::Sender<()>);
    impl PostHook<LaunchEvent> for Running {
        async fn after(
            &self,
            event: &EventEnvelope<LaunchEvent>,
            _: DispatchOutcome,
        ) -> Result<(), CallbackError> {
            notify_running(&self.0, event.payload().state);
            Ok(())
        }
    }

    fn notify_running(sender: &std::sync::mpsc::Sender<()>, state: LaunchState) {
        if state == LaunchState::Running {
            let _ = sender.send(());
        }
    }

    let attempt = LaunchAttempt::begin(job, events).unwrap();
    let (sent, received) = std::sync::mpsc::channel();
    let _running = events
        .register(
            attempt.scope(),
            Registration::post_hook(
                CallbackOptions::new("launch-smoke", 0, DEADLINE),
                Running(sent),
            ),
        )
        .unwrap();
    let outcome = attempt.run(
        Player::Offline(session),
        SettingsSnapshot::download_options(None),
    );
    assert!(received.recv_timeout(DEADLINE).is_ok(), "{outcome:?}");
    assert!(matches!(
        outcome,
        Err(LaunchFailure::StartupFailed(
            axlauncher_core::desktop::launching::StartupFailure::ExitedBeforeReady
        ))
    ));
}
