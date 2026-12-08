use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::mpsc;

use axlauncher_event::{
    CallbackError, DispatchOutcome, PostHook, Registration, ScopedRegistration,
};
use axlauncher_install::prepare::Progress;
use axlauncher_state::profile::{ProfileFolderName, discover};
use axlauncher_storage::{DataDir, DataPath};
use futures::executor::block_on;

use super::super::finalize::ModpackFinalizer;
use super::super::install::{PendingInstall, game::PrepareGame};
use super::super::{
    ModpackGameStage, ModpackGameState, ModpackInstallTerminal, ModpackProgressEvent,
    ModpackTerminalOutcome,
};
use super::*;
use crate::desktop::{
    events::DesktopLifecycle,
    instances::{DesktopInstances, InstanceChange, InstanceCommitted, InstanceCreation},
    settings::{DownloadOptions, SettingsSnapshot},
};

#[path = "inspect.rs"]
mod inspect;
#[path = "manual.rs"]
mod manual;
#[path = "native.rs"]
mod native;
#[path = "options.rs"]
mod options_tests;

const DEADLINE: Duration = Duration::from_secs(5);
const VERSION: &str = "1.20.1";

struct Fixture {
    client: ModpackClient,
    suspended: Suspended,
    events: DesktopEvents,
    _lifecycle: DesktopLifecycle,
    data: DataDir,
    root: tempfile::TempDir,
}

impl Fixture {
    fn new(game: PrepareGame) -> Self {
        let root = tempfile::tempdir().unwrap();
        let data = DataDir::isolated(root.path().join("launcher")).unwrap();
        let lifecycle = DesktopLifecycle::start().unwrap();
        let events = lifecycle.events();
        let suspended = Suspended::default();
        let mut handler = ModpackHandler::new(suspended.clone(), events.download_center());
        handler.prepare_game = game;
        let pipeline = events.command_pipeline(
            ModpackFinalizer::new(events.clone(), suspended.clone()),
            INSTALL_HANDLER,
            handler,
        );
        let client = ModpackClient {
            events: events.clone(),
            pipeline,
        };
        Self {
            client,
            suspended,
            events,
            _lifecycle: lifecycle,
            data,
            root,
        }
    }

    fn pack(&self) -> ModpackInspectView {
        let archive = self.root.path().join("fixture.mrpack");
        zip(
            &archive,
            "modrinth.index.json",
            r#"{
            "formatVersion": 1, "game": "minecraft", "name": "Fixture",
            "versionId": "1", "dependencies": {"minecraft": "1.20.1"}, "files": []
        }"#,
        );
        block_on(self.client.inspect(archive)).unwrap()
    }

    fn request(&self, selected: BTreeSet<String>) -> ModpackRequest {
        ModpackRequest::install(
            self.data.clone(),
            self.pack(),
            selected,
            true,
            "Fixture".into(),
            options(),
            None,
        )
    }

    fn attempt(&self, request: ModpackRequest) -> ModpackInstallResult {
        let mut cancel = ModpackCancellation::default();
        let (_subscription, terminals) =
            observe::<ModpackInstallTerminal>(&self.events, EventScope::System);
        let result = block_on(self.client.submit(request, &mut cancel)).unwrap();
        let terminal = terminals.try_recv().unwrap();
        assert_eq!(terminal.payload().outcome(), result.outcome());
        assert!(terminals.try_recv().is_err());
        result
    }

    fn profiles(&self) -> &Path {
        self.data.path(DataPath::Profiles)
    }
}

fn options() -> DownloadOptions {
    SettingsSnapshot::download_options(None)
}

fn zip(path: &Path, manifest: &str, content: &str) {
    let mut archive = zip::ZipWriter::new(File::create(path).unwrap());
    archive
        .start_file(manifest, zip::write::SimpleFileOptions::default())
        .unwrap();
    archive.write_all(content.as_bytes()).unwrap();
    archive
        .start_file("overrides/marker", zip::write::SimpleFileOptions::default())
        .unwrap();
    archive.write_all(b"bundled").unwrap();
    archive.finish().unwrap();
}

fn game_ready(
    _: DataDir,
    _: crate::desktop::installation::InstallTarget,
    _: DownloadOptions,
    _: axlauncher_event::EventMetadata,
    _: crate::desktop::installation::InstallCancellation,
    _: Option<std::sync::Arc<crate::desktop::installation::StagedMinecraftPack>>,
    progress: super::super::install::game::ProgressReporter,
) -> futures::future::BoxFuture<'static, Result<String, String>> {
    Box::pin(async move {
        progress.game(Progress::Version);
        Ok(VERSION.into())
    })
}

fn game_waiting(
    _: DataDir,
    _: crate::desktop::installation::InstallTarget,
    _: DownloadOptions,
    _: axlauncher_event::EventMetadata,
    cancellation: crate::desktop::installation::InstallCancellation,
    _: Option<std::sync::Arc<crate::desktop::installation::StagedMinecraftPack>>,
    progress: super::super::install::game::ProgressReporter,
) -> futures::future::BoxFuture<'static, Result<String, String>> {
    Box::pin(async move {
        progress.game(Progress::Version);
        progress.game(Progress::Downloading {
            processed: 5,
            total: 1000,
        });
        cancellation.cancelled().await;
        Err("cancelled".into())
    })
}

struct Hook<E>(mpsc::Sender<EventEnvelope<E>>);

impl<E: EventPayload + Clone> PostHook<E> for Hook<E> {
    async fn after(
        &self,
        event: &EventEnvelope<E>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0
            .send(event.clone())
            .map_err(|_| CallbackError::Permanent)
    }
}

fn observe<E: EventPayload + Clone>(
    events: &DesktopEvents,
    scope: EventScope,
) -> (ScopedRegistration, mpsc::Receiver<EventEnvelope<E>>) {
    let (sender, receiver) = mpsc::channel();
    let register = Registration::post_hook(
        CallbackOptions::new(std::any::type_name::<E>(), 0, DEADLINE),
        Hook(sender),
    );
    (events.register(scope, register).unwrap(), receiver)
}

struct ProfileHook(mpsc::Sender<(axlauncher_event::EventMetadata, InstanceChange)>);

impl PostHook<InstanceCommitted> for ProfileHook {
    async fn after(
        &self,
        event: &EventEnvelope<InstanceCommitted>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0
            .send((*event.metadata(), event.payload().commit().change()))
            .map_err(|_| CallbackError::Permanent)
    }
}

#[test]
fn successful_install_promotes_bundled_files_and_versions_the_correlated_profile_commit() {
    let fixture = Fixture::new(game_ready);
    let instances = DesktopInstances::new(fixture.data.clone(), &fixture.events);
    let (sender, commits) = mpsc::channel();
    let _commit_subscription = fixture
        .events
        .register(
            instances.scope(),
            Registration::post_hook(
                CallbackOptions::new("modpack-profile", 0, DEADLINE),
                ProfileHook(sender),
            ),
        )
        .unwrap();
    let mut cancellation = ModpackCancellation::default();
    let (_terminal_subscription, terminals) =
        observe::<ModpackInstallTerminal>(&fixture.events, EventScope::System);
    let result = block_on(
        fixture
            .client
            .submit(fixture.request(BTreeSet::new()), &mut cancellation),
    )
    .unwrap();
    assert!(matches!(
        result.outcome(),
        ModpackTerminalOutcome::Installed {
            root_data_packs: false,
            ..
        }
    ));
    let terminal = terminals.try_recv().unwrap();
    let (commit, change) = commits.recv_timeout(DEADLINE).unwrap();
    assert_eq!(change, InstanceChange::Created(InstanceCreation::Modpack));
    assert_eq!(commit.correlation_id, terminal.metadata().correlation_id);
    assert_eq!(commit.state_version.unwrap().get(), 1);
    assert_eq!(terminal.metadata().state_version, None);
    assert_eq!(
        fs::read(fixture.profiles().join("Fixture/marker")).unwrap(),
        b"bundled"
    );
    assert_eq!(discover(fixture.profiles()).instances.len(), 1);
    assert!(terminals.try_recv().is_err());
    assert!(commits.try_recv().is_err());
}

#[test]
fn rejected_input_gets_one_failure_terminal_without_a_profile() {
    let fixture = Fixture::new(game_ready);
    let result = fixture.attempt(fixture.request(BTreeSet::from(["unknown".into()])));
    assert!(
        matches!(result.outcome(), ModpackTerminalOutcome::Failed { reason } if reason.contains("unknown"))
    );
    assert!(discover(fixture.profiles()).instances.is_empty());
}

#[test]
fn cancel_during_game_preparation_keeps_staging_private_and_settles_once() {
    let fixture = Fixture::new(game_waiting);
    let mut cancellation = ModpackCancellation::default();
    let (_progress_subscription, progresses) =
        observe::<ModpackProgressEvent>(&fixture.events, cancellation.scope());
    let (_terminal_subscription, terminals) =
        observe::<ModpackInstallTerminal>(&fixture.events, EventScope::System);
    let reply = fixture
        .client
        .submit(fixture.request(BTreeSet::new()), &mut cancellation);
    let mut task = None;
    loop {
        let event = progresses.recv_timeout(DEADLINE).unwrap();
        assert_eq!(event.metadata().state_version, None);
        if let Some(observed) = event.payload().task {
            assert_eq!(*task.get_or_insert(observed), observed);
        }
        if event.payload().game != ModpackGameState::Pending {
            assert_eq!(event.payload().task, task);
            assert_eq!(
                event.payload().game,
                ModpackGameState::Preparing(ModpackGameStage::Version)
            );
            break;
        }
    }
    assert_eq!(
        task,
        fixture
            .events
            .download_center()
            .snapshot()
            .1
            .first()
            .map(|task| task.id())
    );
    assert!(discover(fixture.profiles()).instances.is_empty());
    cancellation.cancel();
    assert_eq!(
        block_on(reply).unwrap().outcome(),
        &ModpackTerminalOutcome::Cancelled
    );
    assert_eq!(
        terminals.try_recv().unwrap().payload().outcome(),
        &ModpackTerminalOutcome::Cancelled
    );
    assert!(terminals.try_recv().is_err());
    let deadline = std::time::Instant::now() + DEADLINE;
    while fs::read_dir(fixture.profiles()).unwrap().count() != 0 {
        assert!(
            std::time::Instant::now() < deadline,
            "cancelled staging was not cleaned up"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn an_already_cancelled_command_still_delivers_one_terminal() {
    let fixture = Fixture::new(game_ready);
    let mut cancellation = ModpackCancellation::default();
    let (_subscription, terminals) =
        observe::<ModpackInstallTerminal>(&fixture.events, EventScope::System);
    cancellation.cancel();
    let result = block_on(
        fixture
            .client
            .submit(fixture.request(BTreeSet::new()), &mut cancellation),
    )
    .unwrap();
    assert_eq!(result.outcome(), &ModpackTerminalOutcome::Cancelled);
    assert_eq!(
        terminals.try_recv().unwrap().payload().outcome(),
        result.outcome()
    );
    assert!(terminals.try_recv().is_err());
    assert!(discover(fixture.profiles()).instances.is_empty());
}

#[tokio::test]
async fn a_folder_conflict_keeps_staged_files_for_the_next_attempt() {
    let fixture = Fixture::new(game_ready);
    let pack = fixture.pack().shared_pack();
    let plan = block_on(pack.plan(
        &BTreeSet::new(),
        axlauncher_modpack::PlanOptions::default(),
        &crate::desktop::curseforge::DesktopCurseForge,
    ))
    .unwrap();
    let mut pending = PendingInstall::new(
        fixture.data.clone(),
        ProfileFolderName::new("Recovered").unwrap(),
        plan,
        None,
        super::super::install::begin_task(&fixture.events.download_center(), "Fixture").unwrap(),
    )
    .await
    .unwrap();
    fs::write(pending.seed_prepared_game(VERSION).join("kept"), b"staged").unwrap();
    let resume = fixture.suspended.keep(pending, &fixture.events);
    fs::create_dir(fixture.profiles().join("Blocked")).unwrap();
    let result = fixture.attempt(ModpackRequest::resume(
        resume,
        "Blocked".into(),
        options(),
        BTreeMap::new(),
    ));
    assert!(matches!(
        result.outcome(),
        ModpackTerminalOutcome::NeedsFiles {
            manual_files: 0,
            error: Some(_)
        }
    ));
    let resume = result.into_resume().0.unwrap();
    let result = fixture.attempt(ModpackRequest::resume(
        resume,
        "Recovered".into(),
        options(),
        BTreeMap::new(),
    ));
    assert!(matches!(
        result.outcome(),
        ModpackTerminalOutcome::Installed { .. }
    ));
    assert_eq!(
        fs::read(fixture.profiles().join("Recovered/kept")).unwrap(),
        b"staged"
    );
    assert_eq!(discover(fixture.profiles()).instances.len(), 1);
}
