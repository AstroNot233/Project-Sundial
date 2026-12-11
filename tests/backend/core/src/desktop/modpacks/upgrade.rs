// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::hash_file;
use axlauncher_domain::pack::{LockedFile, PackLink, PackLock, PackPath};
use axlauncher_state::profile::{
    DiscoveredProfile, Game, Profile, StagedProfile, read, read_pack_lock,
};

use super::options_tests::waiting_pack_with_override;
use super::*;
use crate::desktop::{
    content::ContentInstance,
    downloads::{DownloadTaskKind, NeedsAction, TaskId, TaskState},
    modpacks::{
        ModpackResume, PackReviewGroup, ReviewDecision, finalize::finish_options,
        request::UpgradeTarget,
    },
};

#[test]
fn updating_keeps_the_old_link_and_lock_on_the_backup() {
    let fixture = Fixture::new(game_ready);
    let (entry, old_lock) = original(&fixture, b"original");
    let review = review(&fixture, &entry);
    let mut decision = ReviewDecision::default();
    assert!(decision.keeps_backup());
    assert!(!decision.uses_pack("marker"));
    decision.set_use_pack("marker", true);
    let (resume, _) = review.into_resume();
    let updated = fixture.attempt(confirm(resume.unwrap(), decision));
    assert!(
        matches!(
            updated.outcome(),
            ModpackTerminalOutcome::Upgraded {
                backup_cleanup_failed: false,
                ..
            }
        ),
        "{:?}",
        updated.outcome()
    );
    assert_eq!(
        fs::read(entry.directory.join("marker")).unwrap(),
        b"bundled"
    );
    assert_eq!(
        read(&entry.directory).unwrap().unwrap().id(),
        entry.profile.id()
    );
    assert_eq!(link_at(&entry.directory).version_label, "2");
    assert_ne!(read_pack_lock(&entry.directory).unwrap().unwrap(), old_lock);
    let backup = discover(fixture.profiles())
        .instances
        .into_iter()
        .find(|item| item.directory != entry.directory)
        .unwrap();
    assert_eq!(backup.profile.pack(), entry.profile.pack());
    assert_eq!(
        read_pack_lock(&backup.directory).unwrap().unwrap(),
        old_lock
    );
    assert_eq!(
        fs::read(backup.directory.join("marker")).unwrap(),
        b"original"
    );
}

#[test]
fn discarding_backup_recycles_it_and_default_conflict_choice_keeps_the_edit() {
    axlauncher_observability::init(axlauncher_observability::LogConfig::ci()).unwrap();
    let fixture = Fixture::new(game_ready);
    let (entry, lock) = original(&fixture, b"modified");
    let review = review(&fixture, &entry);
    let context = review.review().unwrap();
    assert_eq!(
        context.rows().first().unwrap().group(),
        PackReviewGroup::Conflict
    );
    assert_eq!(context.rows().first().unwrap().path(), "marker");
    let (resume, _) = review.into_resume();
    let mut decision = ReviewDecision::default();
    decision.set_keep_backup(false);
    let updated = fixture.attempt(confirm(resume.unwrap(), decision));
    assert!(
        matches!(
            updated.outcome(),
            ModpackTerminalOutcome::Upgraded {
                backup_cleanup_failed: false,
                ..
            }
        ),
        "{:?}",
        updated.outcome()
    );
    assert_eq!(discover(fixture.profiles()).instances.len(), 1);
    assert_eq!(
        fs::read(entry.directory.join("marker")).unwrap(),
        b"modified"
    );
    assert_eq!(link_at(&entry.directory).version_label, "2");
    assert_eq!(read_pack_lock(&entry.directory).unwrap().unwrap(), lock);
}

#[test]
fn a_file_changed_after_review_aborts_the_swap() {
    let fixture = Fixture::new(game_ready);
    let (entry, lock) = original(&fixture, b"original");
    let review = review(&fixture, &entry);
    fs::write(entry.directory.join("marker"), b"user edit during review").unwrap();
    let (resume, _) = review.into_resume();
    let updated = fixture.attempt(confirm(resume.unwrap(), ReviewDecision::default()));
    assert_eq!(updated.outcome(), &ModpackTerminalOutcome::UpgradeDrift);
    assert_eq!(discover(fixture.profiles()).instances.len(), 1);
    assert_eq!(read_pack_lock(&entry.directory).unwrap().unwrap(), lock);
    assert_eq!(link_at(&entry.directory).version_label, "1");
    assert_eq!(
        fs::read(entry.directory.join("marker")).unwrap(),
        b"user edit during review"
    );
}

#[test]
fn changing_options_from_review_reuses_the_task_and_rebuilds_the_review() {
    let fixture = Fixture::new(game_ready);
    let (entry, _) = original(&fixture, b"original");
    let review = review(&fixture, &entry);
    let (resume, _) = review.into_resume();
    let resume = resume.unwrap();
    let task = resume.task_id();
    let choices = fixture.attempt(ModpackRequest::edit_upgrade_options(
        resume,
        "Fixture".into(),
        options(),
    ));
    assert_eq!(
        choices.outcome(),
        &ModpackTerminalOutcome::NeedsOptions { count: 1 }
    );
    assert!(choices.preselected().is_empty());
    let (resume, _) = choices.into_resume();
    let resume = resume.unwrap();
    assert_eq!(resume.task_id(), task);
    let updated = fixture.attempt(ModpackRequest::choose_options(
        resume,
        BTreeSet::from(["mods/optional.jar".to_owned()]),
        "Fixture".into(),
        options(),
    ));
    let review = updated.review().unwrap();
    assert!(
        review
            .rows()
            .iter()
            .any(|row| row.path() == "mods/optional.jar" && row.group() == PackReviewGroup::Add)
    );
    assert!(review.options().1.contains("mods/optional.jar"));
}

#[test]
fn a_cross_version_upgrade_exposes_both_versions_before_confirmation() {
    let fixture = Fixture::new(game_ready);
    let (entry, _) = original(&fixture, b"original");
    let result = review_for(&fixture, &entry, "1.21.1");
    let game = result.review().unwrap().game_change().unwrap();
    assert_eq!(game.minecraft(), (VERSION, "1.21.1"));
    assert_eq!(game.loaders(), (None, None));
    assert_eq!(
        read(&entry.directory)
            .unwrap()
            .unwrap()
            .game()
            .unwrap()
            .minecraft,
        VERSION
    );
}

#[test]
fn cancellation_before_publication_keeps_the_original_instance() {
    let fixture = Fixture::new(game_waiting);
    let (entry, lock) = original(&fixture, b"original");
    let (resume, _) = review(&fixture, &entry).into_resume();
    let resume = resume.unwrap();
    let task = resume.task_id();
    let mut cancellation = ModpackCancellation::default();
    let (_sub, progress) = observe::<ModpackProgressEvent>(&fixture.events, cancellation.scope());
    let reply = fixture.client.submit(
        confirm(resume, ReviewDecision::default()),
        &mut cancellation,
    );
    loop {
        let event = progress.recv_timeout(DEADLINE).unwrap();
        if matches!(event.payload().game, ModpackGameState::Preparing(_)) {
            break;
        }
    }
    assert!(fixture.events.download_center().cancel(task));
    assert_eq!(
        block_on(reply).unwrap().outcome(),
        &ModpackTerminalOutcome::Cancelled
    );
    assert_eq!(discover(fixture.profiles()).instances.len(), 1);
    assert_eq!(read_pack_lock(&entry.directory).unwrap().unwrap(), lock);
}

#[test]
fn publication_rejects_cancellation_after_entering_the_commit_gate() {
    let fixture = Fixture::new(game_ready);
    let (entry, _) = original(&fixture, b"original");
    let (resume, _) = review(&fixture, &entry).into_resume();
    let resume = resume.unwrap();
    let task = resume.task_id();
    let desktop = DesktopInstances::new(fixture.data.clone(), &fixture.events);
    let (_sub, commits) = observe::<InstanceCommitted>(&fixture.events, desktop.scope());
    let mut cancellation = ModpackCancellation::default();
    let reply = fixture.client.submit(
        confirm(resume, ReviewDecision::default()),
        &mut cancellation,
    );
    let event = commits.recv_timeout(DEADLINE).unwrap();
    assert_eq!(event.payload().commit().change(), InstanceChange::Upgraded);
    assert!(!fixture.events.download_center().cancel(task));
    assert!(matches!(
        block_on(reply).unwrap().outcome(),
        ModpackTerminalOutcome::Upgraded { .. }
    ));
}

fn confirm(resume: ModpackResume, decision: ReviewDecision) -> ModpackRequest {
    ModpackRequest::confirm_review(resume, decision, "Fixture".into(), options())
}

fn link_at(path: &Path) -> PackLink {
    read(path).unwrap().unwrap().pack().unwrap().clone()
}

fn original(fixture: &Fixture, current: &[u8]) -> (DiscoveredProfile, PackLock) {
    original_with_path(fixture, current, "marker")
}

fn original_with_path(
    fixture: &Fixture,
    current: &[u8],
    path: &str,
) -> (DiscoveredProfile, PackLock) {
    use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};
    let option = path.starts_with("mods/optional").then(|| path.to_owned());
    let option_id = option
        .clone()
        .unwrap_or_else(|| "mods/optional.jar".to_owned());
    let link = PackLink {
        project: ProjectRef::new(Platform::Modrinth, "pack"),
        version: VersionRef::new(Platform::Modrinth, "v1"),
        version_label: "1".into(),
        file_name: "fixture.mrpack".into(),
        archive_sha1: "1".repeat(40),
        options: BTreeSet::from([option_id]),
    };
    let staged = StagedProfile::new(fixture.profiles()).unwrap();
    let marker = staged.directory().join(path);
    fs::create_dir_all(marker.parent().unwrap()).unwrap();
    fs::write(&marker, b"original").unwrap();
    let digest = hash_file(&marker, || false).unwrap();
    fs::write(marker, current).unwrap();
    let lock = PackLock {
        files: BTreeMap::from([(
            PackPath::parse(path).unwrap(),
            LockedFile {
                sha1: digest.sha1.to_string(),
                size: digest.size,
                origin: path.starts_with("mods/optional").then(|| {
                    (
                        ProjectRef::new(Platform::Modrinth, "optional-project"),
                        VersionRef::new(Platform::Modrinth, "optional-old"),
                    )
                }),
                option,
                preserved: false,
            },
        )]),
    };
    let profile = Profile::new("Fixture", Some(Game::new(VERSION))).with_pack(link);
    staged
        .publish_named(
            profile,
            VERSION,
            &ProfileFolderName::new("Fixture").unwrap(),
            Some(&lock),
        )
        .unwrap();
    (discover(fixture.profiles()).instances.remove(0), lock)
}

fn review(fixture: &Fixture, entry: &DiscoveredProfile) -> ModpackInstallResult {
    review_for(fixture, entry, VERSION)
}

fn review_for(
    fixture: &Fixture,
    entry: &DiscoveredProfile,
    minecraft: &str,
) -> ModpackInstallResult {
    review_with_override(fixture, entry, minecraft, "marker")
}

fn review_with_override(
    fixture: &Fixture,
    entry: &DiscoveredProfile,
    minecraft: &str,
    path: &str,
) -> ModpackInstallResult {
    let (task, result) = prepare_upgrade(fixture, entry, minecraft, path);
    assert_eq!(result.outcome(), &ModpackTerminalOutcome::NeedsReview);
    assert_eq!(
        task_state(fixture, task),
        TaskState::NeedsAction(NeedsAction::Review)
    );
    result
}

fn prepare_upgrade(
    fixture: &Fixture,
    entry: &DiscoveredProfile,
    minecraft: &str,
    path: &str,
) -> (TaskId, ModpackInstallResult) {
    prepare_selected_upgrade(fixture, entry, minecraft, path, BTreeSet::new())
}

fn prepare_selected_upgrade(
    fixture: &Fixture,
    entry: &DiscoveredProfile,
    minecraft: &str,
    path: &str,
    selected: BTreeSet<String>,
) -> (TaskId, ModpackInstallResult) {
    use axlauncher_domain::content::{Platform, VersionRef};
    let (mut waiting, _) =
        waiting_pack_with_override(fixture, DownloadTaskKind::ModpackUpgrade, minecraft, path);
    let installed = entry.profile.pack().unwrap().clone();
    let release = if installed.version.id() == "v2" {
        "3"
    } else {
        "2"
    };
    waiting.catalog.link.version = VersionRef::new(Platform::Modrinth, format!("v{release}"));
    waiting.catalog.link.version_label = release.into();
    let lock = read_pack_lock(&entry.directory).unwrap().unwrap();
    let defaults = crate::desktop::modpacks::options::upgrade_defaults(&waiting, &installed, &lock);
    waiting.catalog.link.options = crate::desktop::on_test_runtime(defaults).unwrap().unwrap();
    waiting.upgrade = Some(UpgradeTarget {
        source: ContentInstance::new(entry),
        installed,
    });
    let selection = finish_options(Box::new(waiting), &fixture.suspended, &fixture.events);
    assert!(selection.preselected().contains("mods/optional.jar"));
    let (resume, _) = selection.into_resume();
    let resume = resume.unwrap();
    let task = resume.task_id();
    let paused = fixture.attempt(ModpackRequest::choose_options(
        resume,
        selected,
        "Fixture".into(),
        options(),
    ));
    (task, paused)
}

fn task_state(fixture: &Fixture, id: TaskId) -> TaskState {
    fixture
        .events
        .download_center()
        .snapshot()
        .1
        .iter()
        .find(|task| task.id() == id)
        .unwrap()
        .state()
}

#[path = "upgrade/layout.rs"]
mod layout_tests;
