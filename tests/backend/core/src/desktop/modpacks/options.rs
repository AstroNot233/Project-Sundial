// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;

use axlauncher_domain::{
    content::{Platform, ProjectRef, VersionRef},
    pack::PackLink,
};
use axlauncher_state::profile::{read, read_pack_lock};
use axlauncher_storage::ScratchSpace;

use super::*;
use crate::desktop::downloads::{DownloadTaskKind, NeedsAction, TaskState};
use crate::desktop::modpacks::{
    archive::PackArchive,
    finalize::finish_options,
    install::begin_pack_task,
    options::{AwaitingOptions, CatalogInstall, option_labels},
};

#[test]
fn option_pause_resumes_and_publishes_the_pack_link_and_lock() {
    let fixture = Fixture::new(game_ready);
    let (waiting, scratch) = waiting_pack(&fixture);
    let task = waiting.owner.id();
    let paused = finish_options(Box::new(waiting), &fixture.suspended, &fixture.events);
    assert_eq!(
        paused.outcome(),
        &ModpackTerminalOutcome::NeedsOptions { count: 1 }
    );
    assert_eq!(paused.options()[0].id(), "mods/optional.jar");
    let (resume, _) = paused.into_resume();
    let resume = resume.unwrap();
    let wrong = fixture.attempt(ModpackRequest::skip_manual(
        resume.clone(),
        "Fixture".into(),
        options(),
    ));
    assert!(matches!(
        wrong.outcome(),
        ModpackTerminalOutcome::Failed { .. }
    ));
    assert!(scratch.is_dir());
    assert!(matches!(
        state(&fixture, task),
        TaskState::NeedsAction(NeedsAction::ChooseOptions { count: 1 })
    ));

    let install = fixture.attempt(ModpackRequest::choose_options(
        resume,
        BTreeSet::new(),
        "Fixture".into(),
        options(),
    ));
    assert!(matches!(
        install.outcome(),
        ModpackTerminalOutcome::Installed { .. }
    ));
    assert_eq!(state(&fixture, task), TaskState::Completed);
    let directory = fixture.profiles().join("Fixture");
    assert_eq!(
        read(&directory)
            .unwrap()
            .unwrap()
            .pack()
            .unwrap()
            .project
            .id(),
        "pack"
    );
    let lock = read_pack_lock(&directory).unwrap().unwrap();
    assert_eq!(
        lock.files
            .keys()
            .map(|path| path.as_str())
            .collect::<Vec<_>>(),
        ["marker"]
    );
    assert_eq!(lock.files.values().next().unwrap().size, 7);
    wait_for_removal(&scratch);
}

#[test]
fn abandoning_or_cancelling_an_options_pause_releases_its_archive() {
    let fixture = Fixture::new(game_ready);
    for cancel in [false, true] {
        let (waiting, scratch) = waiting_pack(&fixture);
        let task = waiting.owner.id();
        let paused = finish_options(Box::new(waiting), &fixture.suspended, &fixture.events);
        if cancel {
            assert!(fixture.events.download_center().cancel(task));
            wait_for_removal(&scratch);
        }
        drop(paused);
        wait_for_removal(&scratch);
        assert_eq!(state(&fixture, task), TaskState::Cancelled);
    }
}

fn waiting_pack(fixture: &Fixture) -> (AwaitingOptions, PathBuf) {
    waiting_pack_for(fixture, DownloadTaskKind::Modpack, VERSION)
}

pub(super) fn waiting_pack_for(
    fixture: &Fixture,
    kind: DownloadTaskKind,
    minecraft: &str,
) -> (AwaitingOptions, PathBuf) {
    let temporary = fixture.data.scratch(ScratchSpace::Task).unwrap();
    let scratch = temporary.path().to_owned();
    let name = "fixture.mrpack";
    zip(
        &scratch.join(name),
        "modrinth.index.json",
        &r#"{
        "formatVersion":1, "game":"minecraft", "name":"Fixture", "versionId":"1",
        "dependencies":{"minecraft":"1.20.1"}, "files":[{
            "path":"mods/optional.jar", "env":{"client":"optional","server":"unsupported"},
            "fileSize":3, "downloads":["https://cdn.modrinth.com/optional.jar"],
            "hashes":{"sha1":"a9993e364706816aba3e25717850c26c9cd0d89d",
            "sha512":"ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"}
        }] }"#.replace(VERSION, minecraft),
    );
    let archive = PackArchive::inspect_saved(temporary, name).unwrap();
    let options = block_on(option_labels(archive.pack()));
    let link = PackLink {
        project: ProjectRef::new(Platform::Modrinth, "pack"),
        version: VersionRef::new(Platform::Modrinth, "v1"),
        version_label: "1".into(),
        file_name: name.into(),
        archive_sha1: "a".repeat(40),
        options: BTreeSet::new(),
    };
    let owner = begin_pack_task(&fixture.events.download_center(), "Fixture", kind).unwrap();
    (
        AwaitingOptions {
            catalog: CatalogInstall { link, archive },
            data: fixture.data.clone(),
            minecraft: None,
            automatic: true,
            owner,
            options,
            upgrade: None,
        },
        scratch,
    )
}

fn state(fixture: &Fixture, task: crate::desktop::downloads::TaskId) -> TaskState {
    fixture
        .events
        .download_center()
        .snapshot()
        .1
        .iter()
        .find(|entry| entry.id() == task)
        .unwrap()
        .state()
}

fn wait_for_removal(path: &Path) {
    let deadline = std::time::Instant::now() + DEADLINE;
    while path.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "pack scratch was not removed"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
