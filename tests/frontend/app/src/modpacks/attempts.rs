// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use axlauncher_core::desktop::{
    bootstrap::modpack_client,
    downloads::{NeedsAction, TaskState},
    events::DesktopLifecycle,
    settings::SettingsSnapshot,
};
use axlauncher_storage::{DataDir, DataPath};
use axlauncher_ui::{AppContext, Entity};
use futures::executor::block_on;
use gpui::TestAppContext;

use super::*;
use crate::test_zip as zip;

#[test]
fn two_clicks_for_the_same_latest_pack_conflict() {
    let latest = catalog(Provider::Modrinth, "example", None);
    assert!(catalog_conflicts(&latest, &latest));
}

#[test]
fn the_same_catalog_version_conflicts() {
    let release = catalog(Provider::Modrinth, "example", Some("v1"));
    assert!(catalog_conflicts(&release, &release));
}

#[test]
fn explicit_versions_of_one_pack_can_download_separately() {
    let first = catalog(Provider::Modrinth, "example", Some("v1"));
    let second = catalog(Provider::Modrinth, "example", Some("v2"));
    assert!(!catalog_conflicts(&first, &second));
}

#[test]
fn latest_and_explicit_choices_overlap_until_the_task_finishes() {
    let latest = catalog(Provider::Modrinth, "example", None);
    let release = catalog(Provider::Modrinth, "example", Some("v1"));
    assert!(catalog_conflicts(&latest, &release));
    assert!(catalog_conflicts(&release, &latest));
}

#[test]
fn equal_ids_on_separate_catalogs_are_distinct_packs() {
    let first = catalog(Provider::Modrinth, "100", None);
    let second = catalog(Provider::CurseForge, "100", None);
    assert!(!catalog_conflicts(&first, &second));
}

#[test]
fn the_same_version_label_does_not_conflate_projects() {
    let first = catalog(Provider::Modrinth, "first", Some("v1"));
    let second = catalog(Provider::Modrinth, "second", Some("v1"));
    assert!(!catalog_conflicts(&first, &second));
}

#[test]
fn a_catalog_task_waiting_for_a_retry_reserves_its_name_until_abandoned() {
    let fixture = Fixture::new();
    let key = fixture.submit("Catalog");
    let origin = catalog(Provider::Modrinth, "pack", None);
    fixture.wait_for_pause(key);
    fixture.app.update(|cx| {
        fixture.attempts.update(cx, |attempts, cx| {
            attempts.attempts.get_mut(&key).unwrap().discover = Some(origin.clone());
            assert!(attempts.catalog_pending(&origin));
            assert_eq!(
                attempts.pending_catalog_folders(None).collect::<Vec<_>>(),
                ["Catalog"]
            );
            attempts.abandon(key, cx);
            assert!(!attempts.catalog_pending(&origin));
            assert!(attempts.pending_catalog_folders(None).next().is_none());
        });
    });
}

fn catalog(provider: Provider, project: &str, version: Option<&str>) -> DiscoverPack {
    DiscoverPack {
        provider,
        project_id: project.into(),
        version_id: version.map(str::to_owned),
        name: project.into(),
        destination: None,
    }
}

#[test]
fn progress_exposes_the_download_task_before_the_terminal() {
    let fixture = Fixture::new();
    let observed = Rc::new(RefCell::new(Vec::new()));
    let samples = Rc::clone(&observed);
    let record = move |attempts: Entity<ModpackAttempts>,
                       event: &AttemptEvent,
                       cx: &mut axlauncher_ui::App| {
        let (key, terminal) = match event {
            AttemptEvent::Changed(key) => (*key, false),
            AttemptEvent::Finished(key, _) => (*key, true),
        };
        if let Some(id) = attempts.read(cx).get(key).and_then(|attempt| attempt.task) {
            samples.borrow_mut().push((terminal, id));
        }
    };
    let _subscription = fixture
        .app
        .update(|cx| cx.subscribe(&fixture.attempts, record));
    let key = fixture.submit("Order");
    fixture.wait_for_pause(key);
    let task = fixture.task(key);
    let events = observed.borrow();
    assert_eq!(events.last(), Some(&(true, task)));
    assert!(events.contains(&(false, task)));
}

#[test]
fn skip_and_abandon_use_the_selected_download_task() {
    let fixture = Fixture::new();
    let first = fixture.submit("First");
    let second = fixture.submit("Second");
    fixture.wait_for_pause(first);
    fixture.wait_for_pause(second);
    let first_task = fixture.task(first);
    let second_task = fixture.task(second);

    fixture.app.update(|cx| {
        fixture.attempts.update(cx, |attempts, cx| {
            assert_eq!(attempts.by_task(first_task), Some(first));
            assert_eq!(attempts.by_task(second_task), Some(second));
            attempts.dismiss(second, cx);
            assert_eq!(attempts.by_task(second_task), Some(second));
            attempts.skip_files(
                first,
                SettingsSnapshot::download_options(None),
                &fixture.events,
                cx,
            );
            assert!(matches!(
                attempts.get(first).unwrap().phase,
                Phase::Running { .. }
            ));
            attempts.abandon(second, cx);
            assert_eq!(attempts.by_task(second_task), None);
        })
    });

    fixture.wait_for_pause(first);
    assert_eq!(fixture.task(first), first_task);
    fixture.wait_until(|| fixture.staging_count() == 1);
    assert_eq!(fixture.task_state(second_task), Some(TaskState::Cancelled));

    fixture.app.update(|cx| {
        fixture
            .attempts
            .update(cx, |attempts, cx| attempts.abandon(first, cx))
    });
    fixture.wait_until(|| fixture.staging_count() == 0);
    assert_eq!(fixture.task_state(first_task), Some(TaskState::Cancelled));
}

#[test]
fn only_a_finished_attempt_can_be_dismissed() {
    let fixture = Fixture::new();
    let key = fixture.submit("NUL");
    fixture.wait_until(|| {
        fixture.app.update(|cx| {
            matches!(
                fixture
                    .attempts
                    .read(cx)
                    .get(key)
                    .map(|attempt| &attempt.phase),
                Some(Phase::Finished)
            )
        })
    });
    fixture.app.update(|cx| {
        fixture.attempts.update(cx, |attempts, cx| {
            attempts.dismiss(key, cx);
            assert!(attempts.get(key).is_none());
        })
    });
}

struct Fixture {
    _temp: tempfile::TempDir,
    _lifecycle: DesktopLifecycle,
    app: TestAppContext,
    data: DataDir,
    archive: PathBuf,
    events: DesktopEvents,
    attempts: Entity<ModpackAttempts>,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
        let archive = temp.path().join("test.mrpack");
        write_pack(&archive);
        let lifecycle = DesktopLifecycle::start().unwrap();
        let events = lifecycle.events();
        let app = TestAppContext::single();
        let attempts = app.update(|cx| cx.new(|_| ModpackAttempts::new(modpack_client(&events))));
        Self {
            _temp: temp,
            _lifecycle: lifecycle,
            app,
            data,
            archive,
            events,
            attempts,
        }
    }

    fn submit(&self, folder: &str) -> AttemptKey {
        let client = self.app.update(|cx| self.attempts.read(cx).client.clone());
        let pack = block_on(client.inspect(self.archive.clone())).unwrap();
        let request = ModpackRequest::install(
            self.data.clone(),
            pack,
            BTreeSet::new(),
            true,
            folder.into(),
            SettingsSnapshot::download_options(None),
            None,
        );
        let submit = |attempts: &mut ModpackAttempts, cx: &mut Context<'_, ModpackAttempts>| {
            attempts.submit(request, &self.events, cx)
        };
        self.app.update(|cx| self.attempts.update(cx, submit))
    }

    fn wait_until(&self, settled: impl Fn() -> bool) {
        let stop = Instant::now() + Duration::from_secs(10);
        self.app.run_until_parked();
        while !settled() {
            assert!(Instant::now() < stop, "modpack attempt did not settle");
            thread::sleep(Duration::from_millis(10));
            self.app.run_until_parked();
        }
    }

    fn wait_for_pause(&self, key: AttemptKey) {
        let paused = |cx: &mut axlauncher_ui::App| {
            self.attempts
                .read(cx)
                .get(key)
                .is_some_and(|attempt| attempt.resume().is_some())
        };
        self.wait_until(|| self.app.update(paused));
        assert_eq!(
            self.task_state(self.task(key)),
            Some(TaskState::NeedsAction(NeedsAction::Retry))
        );
    }

    fn task(&self, key: AttemptKey) -> TaskId {
        self.app
            .update(|cx| self.attempts.read(cx).get(key).unwrap().task.unwrap())
    }

    fn task_state(&self, id: TaskId) -> Option<TaskState> {
        self.events
            .download_center()
            .snapshot()
            .1
            .into_iter()
            .find(|task| task.id() == id)
            .map(|task| task.state())
    }

    fn staging_count(&self) -> usize {
        fs::read_dir(self.data.path(DataPath::Profiles))
            .unwrap()
            .count()
    }
}

fn write_pack(path: &Path) {
    // The test desktop has no installation worker, so a valid local pack pauses for retry.
    let mut archive = zip::ZipWriter::new(File::create(path).unwrap());
    archive
        .start_file(
            "modrinth.index.json",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
    archive.write_all(br#"{"formatVersion":1,"game":"minecraft","name":"Test","versionId":"1","dependencies":{"minecraft":"1.21.1"},"files":[]}"#).unwrap();
    archive.finish().unwrap();
}
