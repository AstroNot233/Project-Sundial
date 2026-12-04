use axlauncher_core::desktop::settings::SettingsSnapshot;
use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use axlauncher_core::desktop::events::{DesktopEvents, DesktopLifecycle};
use axlauncher_core::desktop::installation::{
    InstallEvent, InstallOutcome, InstallRequest, InstallState, InstallTarget, InstallTerminal,
};
use axlauncher_core::event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, EventScope, PostHook,
    Registration,
};
use axlauncher_download_spi::{DownloadJob, FileDownloader};
use axlauncher_install::prepare::Progress;
use axlauncher_network::MirrorSettings;
use axlauncher_state::profile::{Game, Profile, StagedProfile};
use axlauncher_storage::{DataDir, DataPath, Directory, GameAccess, VersionPath};
use axlauncher_worker::downloads::{Downloads, Route};
use axlauncher_worker::installation::{Command, JavaPaths, Reply, Target, Update, install};
use axlauncher_worker::{Cancellation, Event, Service, WorkerKind};

use super::process_control::kill;
use super::{DEADLINE, Fixture, LocalFile, finish, local_file, run, stand_in};

const MINECRAFT: &str = "fixture-vanilla";
const CLIENT_HASH: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";

fn manifest(data: &DataDir, url: &str) {
    let path = data.game().version_path(MINECRAFT, VersionPath::Document);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        path,
        serde_json::to_vec(&serde_json::json!({
            "id": MINECRAFT, "downloads": {"client": {"url": url, "size": 3, "sha1": CLIENT_HASH}}
        }))
        .unwrap(),
    )
    .unwrap();
}

fn command(data: &DataDir) -> Command {
    Command::new(
        data,
        Target::new(MINECRAFT.into(), None),
        MirrorSettings::default(),
        1,
        JavaPaths::new(Vec::new(), Vec::new()),
    )
}

async fn wait_http(server: &LocalFile) {
    let start = Instant::now();
    while server.ready.try_recv().is_err() {
        assert!(start.elapsed() < DEADLINE, "local request did not arrive");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn embedded_install_relays_files_and_drains_only_its_own_writes() {
    let mut fixture = Fixture::new();
    let cache = fixture
        .data
        .path(DataPath::Root)
        .with_file_name("alternate cache");
    fixture
        .data
        .set_directory(Directory::AppCache, Some(&cache))
        .unwrap();
    fixture
        .images
        .configure_for_executable(fixture.source_executable.clone());
    assert!(!fixture.has_extracted_libraries());
    let launch = fixture.data.game().lock(GameAccess::Launch).unwrap();
    let downloads = Downloads::new(fixture.data.clone(), Route::default());
    let error = run(install(
        &fixture.data,
        command(&fixture.data),
        downloads.clone(),
        Cancellation::default(),
        |_, _| unreachable!(),
        |_| unreachable!(),
    ))
    .unwrap_err();
    assert!(error.contains("Cannot lock shared game files"), "{error}");
    assert!(!fixture.has_extracted_libraries());
    drop(launch);

    relay_and_cancel(&fixture, &downloads);
    finish_staged(&fixture, downloads);
}

fn relay_and_cancel(fixture: &Fixture, downloads: &Downloads) {
    let game = fixture.data.game();
    let (url, stalled) = local_file(true);
    let (other_url, mut other_server) = local_file(true);
    manifest(&fixture.data, &url);
    let other_path = fixture.root.path().join("other.bin");
    let cancel = Cancellation::default();
    let data = &fixture.data;
    let (result, other) = run(async {
        let installation = install(
            data,
            command(data),
            downloads.clone(),
            cancel.clone(),
            |_, _| unreachable!(),
            |_| {},
        );
        let sources = [&*other_url];
        let other = downloads.download(download_job(&sources, &other_path), None);
        let mut installation = std::pin::pin!(installation);
        let mut other = std::pin::pin!(other);
        tokio::select! {
            result = &mut installation => panic!("installation completed before its stalled download: {result:?}"),
            result = &mut other => panic!("unrelated download did not stall at the fixture: {result:?}"),
            () = wait_for_relays(data, &stalled, &other_server) => (),
        }
        cancel.cancel();
        other_server.finish();
        tokio::join!(installation, other)
    });
    assert!(result.unwrap_err().contains("cancelled"));
    other.unwrap();
    assert_eq!(fs::read(other_path).unwrap(), b"abc");
    assert!(
        !game
            .version_path(MINECRAFT, VersionPath::ClientJar)
            .exists()
    );
    assert!(game.lock(GameAccess::Launch).is_ok());
    fixture.wait_for_cleanup();
}

async fn wait_for_relays(data: &DataDir, stalled: &LocalFile, other: &LocalFile) {
    wait_http(stalled).await;
    wait_http(other).await;
    assert_eq!(
        fs::read_dir(data.path(DataPath::Cache).join("workers"))
            .unwrap()
            .count(),
        2
    );
    assert!(data.game().lock(GameAccess::Launch).is_err());
    assert!(data.game().lock(GameAccess::Install).is_err());
}

fn download_job<'a>(sources: &'a [&'a str], destination: &'a Path) -> DownloadJob<'a> {
    DownloadJob {
        sources,
        destination,
        sha1: Some(CLIENT_HASH),
        sha1_alternatives: &[],
        size: Some(3),
        mode: axlauncher_download_spi::DownloadMode::Batch,
    }
}

fn finish_staged(fixture: &Fixture, downloads: Downloads) {
    let data = &fixture.data;
    let (url, _server) = local_file(false);
    manifest(data, &url);
    let stage = StagedProfile::new(data.path(DataPath::Profiles)).unwrap();
    let profile = Profile::new("install fixture", Some(Game::new(MINECRAFT)));
    let mut phases = Vec::new();
    let resolved = run(install(
        data,
        command(data),
        downloads,
        Cancellation::default(),
        |_, _| unreachable!(),
        |update| {
            if let Update::Progress(progress) = update {
                phases.push(progress);
            }
        },
    ))
    .unwrap();
    assert!(phases.contains(&Progress::Downloading {
        processed: 1,
        total: 1
    }));
    assert_eq!(resolved, MINECRAFT);
    assert!(
        axlauncher_state::profile::discover(data.path(DataPath::Profiles))
            .instances
            .is_empty()
    );
    fs::write(stage.directory().join("pack-file"), b"pack files finished").unwrap();
    let published = stage.publish_installed(profile, &resolved).unwrap();
    assert!(published.join("pack-file").is_file());
    assert_eq!(
        fs::read(data.game().version_path(MINECRAFT, VersionPath::ClientJar)).unwrap(),
        b"abc"
    );
    fixture.wait_for_cleanup();
}

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn embedded_install_process_is_reaped_after_cancelled_request() {
    let fixture = Fixture::new();
    manifest(&fixture.data, "http://127.0.0.1:9/file");
    let worker = Service::<Reply>::for_executable(
        WorkerKind::Install,
        fixture.images.install,
        fixture.executable.clone(),
    );
    let mut request = worker
        .request(&fixture.data, command(&fixture.data))
        .unwrap();
    let pid = worker.running_id().unwrap();
    run(async {
        loop {
            match request.next().await {
                Some(Event::Reply(Reply::Download { .. })) => break,
                Some(Event::Reply(_)) => (),
                _ => panic!("worker stopped before it relayed a file"),
            }
        }
        request.cancel();
        assert!(
            finish(&mut request)
                .await
                .unwrap_err()
                .contains("cancelled")
        );
    });
    worker.close_and_wait();
    assert!(stand_in::wait_dead(pid));
    fixture.wait_for_cleanup();
}

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn killing_an_install_worker_terminates_its_child_writer() {
    let fixture = Fixture::new();
    let child = stand_in::compile(fixture.root.path());
    let worker =
        Service::<Reply>::for_executable(WorkerKind::Install, fixture.images.install, child);
    let mut request = worker
        .request(&fixture.data, command(&fixture.data))
        .unwrap();
    let worker_pid = worker.running_id().unwrap();
    let child_pid = stand_in::wait_pid(fixture.root.path());
    kill(worker_pid);
    assert!(run(finish(&mut request)).is_err());
    worker.close_and_wait();
    assert!(stand_in::wait_dead(worker_pid));
    assert!(stand_in::wait_dead(child_pid));
    fixture.wait_for_cleanup();
}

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

    let lock = fixture.data.game().lock(GameAccess::Launch).unwrap();
    let failed = request();
    let (observer, terminal, mut observed) = observe_install(&events, &failed);
    assert!(
        failed
            .install(fixture.root.path())
            .unwrap_err()
            .contains("Cannot lock shared game files")
    );
    assert_install_outcome(&mut observed, InstallOutcome::Failed);
    drop((observer, terminal));
    drop(lock);

    let (url, _server) = local_file(false);
    manifest(&fixture.data, &url);
    let successful = request();
    let (observer, terminal, mut observed) = observe_install(&events, &successful);
    assert_eq!(successful.install(fixture.root.path()).unwrap(), None);
    assert_install_outcome(&mut observed, InstallOutcome::Ready);
    drop((observer, terminal));
    fs::remove_file(
        fixture
            .data
            .game()
            .version_path(MINECRAFT, VersionPath::ClientJar),
    )
    .unwrap();

    assert_cancelled_install(&fixture, &events, request());
    fixture.wait_for_cleanup();
}

fn assert_cancelled_install(fixture: &Fixture, events: &DesktopEvents, request: InstallRequest) {
    let (url, stalled) = local_file(true);
    manifest(&fixture.data, &url);
    let task = events
        .download_center()
        .begin(
            axlauncher_core::desktop::downloads::DownloadTaskKind::Install {
                purpose: axlauncher_core::desktop::installation::InstallPurpose::Profile,
            },
            "Cancelled fixture",
            &[axlauncher_core::desktop::downloads::StageKind::GameMetadata],
        )
        .unwrap();
    let cancellation = task.cancellation();
    let cancelled = request.with_task(task.stages());
    let (_observer, _terminal, mut observed) = observe_install(events, &cancelled);
    let result = std::thread::scope(|scope| {
        let installing = scope.spawn(move || cancelled.install(fixture.root.path()));
        stalled.ready.recv_timeout(DEADLINE).unwrap();
        cancellation.cancel();
        installing.join().unwrap()
    });
    assert_eq!(result.unwrap_err(), "Installation cancelled.");
    assert_install_outcome(&mut observed, InstallOutcome::Canceled);
    assert!(fixture.data.game().lock(GameAccess::Launch).is_ok());
}

struct InstallEvents(mpsc::Sender<InstallState>);

impl PostHook<InstallEvent> for InstallEvents {
    async fn after(
        &self,
        event: &EventEnvelope<InstallEvent>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0.send(event.payload().state).unwrap();
        Ok(())
    }
}

struct InstallTerminals(mpsc::Sender<InstallOutcome>);

impl PostHook<InstallTerminal> for InstallTerminals {
    async fn after(
        &self,
        event: &EventEnvelope<InstallTerminal>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0.send(event.payload().outcome()).unwrap();
        Ok(())
    }
}

fn observe_install(
    events: &DesktopEvents,
    request: &InstallRequest,
) -> (
    axlauncher_core::event::ScopedRegistration,
    axlauncher_core::event::ScopedRegistration,
    InstallationObservation,
) {
    let (sent, received) = mpsc::channel();
    let options = CallbackOptions::new("install-smoke", 0, DEADLINE);
    let observer = events
        .register(
            request.scope(),
            Registration::post_hook(options, InstallEvents(sent)),
        )
        .unwrap();
    let (terminal, outcomes) = mpsc::channel();
    let terminal_observer = events
        .register(
            EventScope::System,
            Registration::post_hook(
                CallbackOptions::new("install-smoke-terminal", 0, DEADLINE),
                InstallTerminals(terminal),
            ),
        )
        .unwrap();
    (
        observer,
        terminal_observer,
        InstallationObservation {
            states: received,
            outcomes,
        },
    )
}

struct InstallationObservation {
    states: mpsc::Receiver<InstallState>,
    outcomes: mpsc::Receiver<InstallOutcome>,
}

fn assert_install_outcome(observed: &mut InstallationObservation, expected: InstallOutcome) {
    assert_eq!(
        observed.states.recv_timeout(DEADLINE).unwrap(),
        InstallState::Requested { retry: false }
    );
    assert_eq!(
        observed.states.recv_timeout(DEADLINE).unwrap(),
        InstallState::Started
    );
    assert_eq!(observed.outcomes.recv_timeout(DEADLINE).unwrap(), expected);
}
