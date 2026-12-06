// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{cell::Cell, path::PathBuf};

use axlauncher_storage::{DataDir, DataPath};

use super::*;
use crate::profile::{Game, create, lock_content_files, read};

const ENABLED: &str = "old.jar";
const DISABLED: &str = "old.jar.disabled";
const NEW: &str = "new.jar";

struct Fixture {
    _root: tempfile::TempDir,
    directory: PathBuf,
    files: ContentFiles,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let data = DataDir::isolated(root.path()).unwrap();
        let directory = create(
            data.path(DataPath::Profiles),
            "Example",
            Game::new("1.21.11"),
        )
        .unwrap();
        let profile = read(&directory).unwrap().unwrap();
        let files = lock_content_files(&data, &directory, profile.id()).unwrap();
        Self {
            _root: root,
            directory,
            files,
        }
    }

    fn basis(&self) -> ContentBasis {
        content_basis(&self.directory, &ContentDestination::Mods).unwrap()
    }

    fn mods(&self) -> PathBuf {
        ManagedFile::InstanceMods.path(&self.directory)
    }

    fn journal(&self) -> PathBuf {
        ManagedFile::ContentChangeJournal.path(self.files.staging_root())
    }

    fn stage(&self, name: &str) -> (crate::profile::ContentStage, PathBuf) {
        let stage = self.files.stage().unwrap();
        let path = stage.path().join(name);
        fs::write(&path, name).unwrap();
        (stage, path)
    }

    fn disabled(&self) -> [String; 1] {
        fs::create_dir(self.mods()).unwrap();
        fs::write(self.mods().join(DISABLED), b"original").unwrap();
        [format!("mods/{DISABLED}")]
    }
}

fn changes<'a>(
    basis: &'a ContentBasis,
    additions: &'a [ContentAddition<'a>],
    enables: &'a [String],
) -> ContentChangeSet<'a> {
    ContentChangeSet {
        destination: &ContentDestination::Mods,
        basis,
        additions,
        enables,
    }
}

#[test]
fn a_changed_directory_basis_prevents_any_writes() {
    let fixture = Fixture::new();
    let basis = fixture.basis();
    let (_stage, path) = fixture.stage(NEW);
    fs::create_dir(fixture.mods()).unwrap();
    fs::write(fixture.mods().join("outside.jar"), b"outside").unwrap();
    let additions = [ContentAddition {
        staged: &path,
        file_name: NEW,
    }];
    assert!(matches!(
        fixture.files.apply(changes(&basis, &additions, &[])),
        Err(ContentChangeError::Stale)
    ));
    assert!(!fixture.mods().join(NEW).exists());
    assert!(!fixture.journal().exists());
    assert!(path.is_file());
}

#[test]
fn change_sets_reject_case_collisions_with_files_and_other_actions() {
    let fixture = Fixture::new();
    let enables = fixture.disabled();
    fs::write(fixture.mods().join("Unrelated.jar"), b"outside").unwrap();
    let (_first, first) = fixture.stage("one.jar");
    let (_second, second) = fixture.stage("two.jar");
    let basis = fixture.basis();
    for names in [
        ["unrelated.jar", "fresh.jar"],
        ["Fresh.jar", "fresh.jar"],
        ["OLD.JAR", "fresh.jar"],
    ] {
        let additions = [
            ContentAddition {
                staged: &first,
                file_name: names[0],
            },
            ContentAddition {
                staged: &second,
                file_name: names[1],
            },
        ];
        assert!(matches!(
            fixture.files.apply(changes(&basis, &additions, &enables)),
            Err(ContentChangeError::TargetExists)
        ));
    }
    assert_eq!(fixture.basis(), basis);
    assert!(!fixture.journal().exists());
}

#[test]
fn failure_on_the_second_move_restores_the_first_and_removes_the_new_directory() {
    let fixture = Fixture::new();
    let (_first, first) = fixture.stage("one.jar");
    let (_second, second) = fixture.stage("two.jar");
    let additions = [
        ContentAddition {
            staged: &first,
            file_name: "one.jar",
        },
        ContentAddition {
            staged: &second,
            file_name: "two.jar",
        },
    ];
    let moves = Cell::new(0);
    let result =
        fixture
            .files
            .apply_with(changes(&fixture.basis(), &additions, &[]), |from, to| {
                moves.set(moves.get() + 1);
                if moves.get() == 2 {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                move_file(from, to)
            });
    assert!(matches!(result, Err(ContentChangeError::File(_))));
    assert_eq!(moves.get(), 2);
    assert_eq!(fs::read(first).unwrap(), b"one.jar");
    assert_eq!(fs::read(second).unwrap(), b"two.jar");
    assert!(!fixture.mods().exists());
    assert!(!fixture.journal().exists());
}

#[test]
fn interrupted_changes_restore_disables_even_if_the_download_stage_was_removed() {
    let fixture = Fixture::new();
    let enables = fixture.disabled();
    let basis = fixture.basis();
    let (stage, path) = fixture.stage(NEW);
    let additions = [ContentAddition {
        staged: &path,
        file_name: NEW,
    }];
    let folder = ResourceDirectory::new(&fixture.directory, &ContentDestination::Mods).unwrap();
    let moves = fixture
        .files
        .changes(&folder, &basis, &changes(&basis, &additions, &enables))
        .unwrap();
    Journal::new(ContentDestination::Mods, None, false, moves)
        .write(&fixture.journal())
        .unwrap();
    move_file(&path, &fixture.mods().join(NEW)).unwrap();
    move_file(
        &fixture.mods().join(DISABLED),
        &fixture.mods().join(ENABLED),
    )
    .unwrap();
    drop(stage);
    drop(fixture.files.stage().unwrap());
    assert_eq!(fixture.basis(), basis);
    assert!(!fixture.mods().join(NEW).exists());
    assert!(!fixture.mods().join(ENABLED).exists());
    assert!(!fixture.journal().exists());
}

#[test]
fn an_addition_creates_the_missing_mods_directory() {
    let fixture = Fixture::new();
    let (_stage, path) = fixture.stage(NEW);
    let additions = [ContentAddition {
        staged: &path,
        file_name: NEW,
    }];
    fixture
        .files
        .apply(changes(&fixture.basis(), &additions, &[]))
        .unwrap();
    assert_eq!(fs::read(fixture.mods().join(NEW)).unwrap(), NEW.as_bytes());
    assert!(!path.exists());
    assert!(!fixture.journal().exists());
}

#[test]
fn pack_changes_and_recovery_use_the_selected_directory() {
    for destination in [
        ContentDestination::ResourcePacks,
        ContentDestination::ShaderPacks,
    ] {
        let fixture = Fixture::new();
        let basis = content_basis(&fixture.directory, &destination).unwrap();
        let (_stage, path) = fixture.stage("pack.zip");
        let additions = [ContentAddition {
            staged: &path,
            file_name: "pack.zip",
        }];
        let set = ContentChangeSet {
            destination: &destination,
            basis: &basis,
            additions: &additions,
            enables: &[],
        };
        let folder = ResourceDirectory::new(&fixture.directory, &destination).unwrap();
        let moves = fixture.files.changes(&folder, &basis, &set).unwrap();
        Journal::new(destination.clone(), None, true, moves)
            .write(&fixture.journal())
            .unwrap();
        fs::create_dir(folder.path()).unwrap();
        let installed = folder.file_path("pack.zip");
        move_file(&path, &installed).unwrap();

        drop(fixture.files.stage().unwrap());
        assert!(!folder.path().exists());
        assert!(!fixture.journal().exists());
        fixture.files.apply(set).unwrap();
        assert_eq!(fs::read(installed).unwrap(), b"pack.zip");
        assert!(!fixture.mods().exists());
    }
}

#[test]
fn data_pack_publication_requires_the_reviewed_world() {
    let fixture = Fixture::new();
    let saves = ManagedFile::InstanceSaves.path(&fixture.directory);
    let first = saves.join("First World");
    let second = saves.join("Second World");
    for world in [&first, &second] {
        fs::create_dir_all(world).unwrap();
        fs::write(world.join("level.dat"), b"save").unwrap();
    }
    let destination = ContentDestination::DataPacks("First World".into());
    let basis = content_basis(&fixture.directory, &destination).unwrap();
    let (_stage, path) = fixture.stage("pack.zip");
    let additions = [ContentAddition {
        staged: &path,
        file_name: "pack.zip",
    }];
    let set = ContentChangeSet {
        destination: &destination,
        basis: &basis,
        additions: &additions,
        enables: &[],
    };
    fs::write(first.join("level.dat"), b"changed save").unwrap();
    assert!(matches!(
        fixture.files.apply(set),
        Err(ContentChangeError::Stale)
    ));
    assert!(!ManagedFile::WorldDataPacks.path(&first).exists());
    let current = content_basis(&fixture.directory, &destination).unwrap();
    fixture
        .files
        .apply(ContentChangeSet {
            basis: &current,
            ..set
        })
        .unwrap();
    assert!(
        ManagedFile::WorldDataPacks
            .path(&first)
            .join("pack.zip")
            .is_file()
    );
    assert!(!ManagedFile::WorldDataPacks.path(&second).exists());
    assert!(matches!(
        content_basis(
            &fixture.directory,
            &ContentDestination::DataPacks("../outside".into())
        ),
        Err(ContentChangeError::InvalidPath)
    ));
}
