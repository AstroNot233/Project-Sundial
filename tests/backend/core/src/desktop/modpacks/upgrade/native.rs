// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::hash_file;
use axlauncher_domain::{
    content::{Platform, ProjectRef, VersionRef},
    pack::{LockedFile, PackLink, PackLock, PackPath},
};
use axlauncher_minecraft_instances::StagedInstance;
use axlauncher_storage::{GameAccess, GameDir, GameLayout, ManagedFile, VersionPath};

use super::{
    native::{native_ready, registered},
    options_tests::waiting_pack_for,
    *,
};
use crate::desktop::{
    downloads::{DownloadTaskKind, NeedsAction, TaskState},
    instance_discovery::discover_root,
    instance_model::{Instance, InstanceRoot},
    modpacks::{PackReviewGroup, ReviewDecision, finalize::finish_options, request::UpgradeTarget},
};

const NEW_GAME: &str = "1.21.1";
const NAME: &str = "Fixture";

#[test]
fn native_upgrade_keeps_the_version_identity_and_a_launchable_backup() {
    let source = NativeFixture::new();
    let paused = source.review();
    let review = paused.review().unwrap();
    assert_eq!(
        review.game_change().unwrap().minecraft(),
        (VERSION, NEW_GAME)
    );
    assert!(
        review
            .rows()
            .iter()
            .any(|row| row.group() == PackReviewGroup::Conflict && row.path() == "marker")
    );
    let mut decision = ReviewDecision::default();
    decision.set_use_pack("marker", true);
    let (finished, entries) = source.finish(paused, decision);
    assert_eq!(
        finished.outcome(),
        &ModpackTerminalOutcome::Upgraded {
            instance: source.original.id(),
            backup_cleanup_failed: false
        }
    );
    assert_eq!(entries.len(), 2);
    let current = entries
        .iter()
        .find(|entry| entry.id() == source.original.id())
        .unwrap();
    let backup = entries
        .iter()
        .find(|entry| entry.id() != source.original.id())
        .unwrap();
    assert_eq!(current.game().unwrap().base(), Some(NEW_GAME));
    assert_eq!(current.pack_link().unwrap().version_label, "2");
    assert_eq!(backup.game().unwrap().base(), Some(VERSION));
    assert_eq!(backup.pack_link(), source.original.pack_link());
    assert_eq!(fs::read(source.path().join("marker")).unwrap(), b"bundled");
    assert_eq!(
        fs::read(source.path().join("saves/world/level.dat")).unwrap(),
        b"save"
    );
    assert_eq!(
        fs::read(backup.location().directory().join("marker")).unwrap(),
        b"local edit"
    );
    assert_backup(&source);
}

fn assert_backup(source: &NativeFixture) {
    let (entries, _) = axlauncher_minecraft_instances::discover(&source.tree)
        .unwrap()
        .into_parts();
    let backup = entries.iter().find(|entry| entry.folder() != NAME).unwrap();
    assert_eq!(backup.read_pack_lock().unwrap().unwrap(), source.lock);
    let jar = source
        .tree
        .version_path(backup.folder(), VersionPath::ClientJar);
    assert_eq!(fs::read(jar).unwrap(), b"old client");
}

#[test]
fn native_backup_can_be_recycled_and_kept_edits_retain_their_lock() {
    let source = NativeFixture::new();
    let mut decision = ReviewDecision::default();
    decision.set_keep_backup(false);
    let (finished, entries) = source.finish(source.review(), decision);
    assert_eq!(
        finished.outcome(),
        &ModpackTerminalOutcome::Upgraded {
            instance: source.original.id(),
            backup_cleanup_failed: false
        }
    );
    assert_eq!(entries.len(), 1);
    assert_eq!(
        fs::read(source.path().join("marker")).unwrap(),
        b"local edit"
    );
    let (native, _) = axlauncher_minecraft_instances::discover(&source.tree)
        .unwrap()
        .into_parts();
    assert_eq!(
        native.first().unwrap().read_pack_lock().unwrap().unwrap(),
        source.lock
    );
}

#[test]
fn a_native_file_edit_after_review_aborts_without_swapping_the_version() {
    let source = NativeFixture::new();
    let paused = source.review();
    fs::write(source.path().join("marker"), b"changed again").unwrap();
    let (finished, entries) = source.finish(paused, ReviewDecision::default());
    assert_eq!(finished.outcome(), &ModpackTerminalOutcome::UpgradeDrift);
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries.first().unwrap().pack_link(),
        source.original.pack_link()
    );
    assert_eq!(
        fs::read(source.path().join("marker")).unwrap(),
        b"changed again"
    );
}

#[test]
fn a_native_install_lock_prevents_publication() {
    let source = NativeFixture::new();
    let paused = source.review();
    let _lock = source.tree.lock(GameAccess::Install).unwrap();
    let (finished, entries) = source.finish(paused, ReviewDecision::default());
    assert!(matches!(
        finished.outcome(),
        ModpackTerminalOutcome::Failed { .. }
    ));
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries.first().unwrap().pack_link(),
        source.original.pack_link()
    );
}

struct NativeFixture {
    fixture: Fixture,
    root: InstanceRoot,
    tree: GameDir,
    original: Instance,
    lock: PackLock,
}

impl NativeFixture {
    fn new() -> Self {
        let fixture = Fixture::new(native_ready);
        let root = registered(&fixture);
        let tree = GameDir::new(
            root.path(),
            GameLayout::Minecraft {
                launcher_cache: fixture.data.path(DataPath::Cache).to_owned(),
            },
        );
        let mut staged = StagedInstance::new(tree.clone(), NAME).unwrap();
        let lock = seed(&staged);
        staged.set_pack(&linked(), &lock).unwrap();
        staged.publish(VERSION).unwrap();
        let root = InstanceRoot::Minecraft(root);
        let original = discover_root(&fixture.data, &root).instances.remove(0);
        assert!(ModpackClient::can_check_update(&original));
        Self {
            fixture,
            root,
            tree,
            original,
            lock,
        }
    }

    fn path(&self) -> PathBuf {
        self.original.location().directory().to_owned()
    }

    fn review(&self) -> ModpackInstallResult {
        let fixture = &self.fixture;
        let (mut waiting, _) =
            waiting_pack_for(fixture, DownloadTaskKind::ModpackUpgrade, NEW_GAME);
        waiting.catalog.link.version = VersionRef::new(Platform::Modrinth, "v2");
        waiting.catalog.link.version_label = "2".into();
        waiting.upgrade = Some(UpgradeTarget {
            source: self.original.content_instance().unwrap(),
            installed: self.original.pack_link().unwrap().clone(),
        });
        let (resume, _) =
            finish_options(Box::new(waiting), &fixture.suspended, &fixture.events).into_resume();
        let task = resume.as_ref().unwrap().task_id();
        assert!(resume.as_ref().unwrap().is_minecraft());
        let result = fixture.attempt(ModpackRequest::choose_options(
            resume.unwrap(),
            BTreeSet::new(),
            NAME.into(),
            options(),
        ));
        assert_eq!(result.outcome(), &ModpackTerminalOutcome::NeedsReview);
        assert!(
            fixture
                .events
                .download_center()
                .snapshot()
                .1
                .iter()
                .any(|item| item.id() == task
                    && item.state() == TaskState::NeedsAction(NeedsAction::Review))
        );
        result
    }

    fn finish(
        &self,
        review: ModpackInstallResult,
        decision: ReviewDecision,
    ) -> (ModpackInstallResult, Vec<Instance>) {
        let (resume, _) = review.into_resume();
        let result = self.fixture.attempt(ModpackRequest::confirm_review(
            resume.unwrap(),
            decision,
            NAME.into(),
            options(),
        ));
        let entries = discover_root(&self.fixture.data, &self.root).instances;
        (result, entries)
    }
}

fn linked() -> PackLink {
    PackLink {
        project: ProjectRef::new(Platform::Modrinth, "pack"),
        version: VersionRef::new(Platform::Modrinth, "v1"),
        version_label: "1".into(),
        file_name: "fixture.mrpack".into(),
        archive_sha1: "1".repeat(40),
        options: BTreeSet::new(),
    }
}

fn seed(staged: &StagedInstance) -> PackLock {
    let directory = staged.directory();
    fs::write(
        ManagedFile::MinecraftVanillaInput.path(staged.staging()),
        br#"{"id":"1.20.1","clientVersion":"1.20.1"}"#,
    )
    .unwrap();
    fs::write(
        ManagedFile::MinecraftStagedClient(NAME).path(staged.staging()),
        b"old client",
    )
    .unwrap();
    fs::create_dir_all(directory.join("saves/world")).unwrap();
    fs::write(directory.join("saves/world/level.dat"), b"save").unwrap();
    let marker = directory.join("marker");
    fs::write(&marker, b"original").unwrap();
    let digest = hash_file(&marker, || false).unwrap();
    fs::write(&marker, b"local edit").unwrap();
    let file = LockedFile {
        sha1: digest.sha1.to_string(),
        size: digest.size,
        origin: None,
        option: None,
        preserved: false,
    };
    PackLock {
        files: BTreeMap::from([(PackPath::parse("marker").unwrap(), file)]),
    }
}
