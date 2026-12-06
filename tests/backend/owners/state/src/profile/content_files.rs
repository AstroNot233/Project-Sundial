// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::SystemTime;

use axlauncher_storage::DataPath;

use super::super::{Game, create, read};
use super::*;

const OLD_NAME: &str = "old.jar.disabled";
const OLD_PATH: &str = "mods/old.jar.disabled";
const NEW_NAME: &str = "new.jar";

struct Fixture {
    _root: tempfile::TempDir,
    data: DataDir,
    directory: PathBuf,
    id: String,
    mods: PathBuf,
    old: PathBuf,
    staged: PathBuf,
    stamp: ContentFileStamp,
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
        let id = read(&directory).unwrap().unwrap().id().to_owned();
        let mods = ManagedFile::InstanceMods.path(&directory);
        fs::create_dir(&mods).unwrap();
        let old = mods.join(OLD_NAME);
        fs::write(&old, b"installed").unwrap();
        let modified = old.metadata().unwrap().modified().unwrap();
        let stage = ManagedFile::InstanceContentStaging
            .path(&directory)
            .join("job");
        fs::create_dir_all(&stage).unwrap();
        let staged = stage.join(NEW_NAME);
        fs::write(&staged, b"downloaded").unwrap();
        Self {
            _root: root,
            data,
            directory,
            id,
            mods,
            old,
            staged,
            stamp: ContentFileStamp { size: 9, modified },
        }
    }

    fn request(&self) -> ContentReplacement<'_> {
        ContentReplacement {
            old_relative_path: OLD_PATH,
            expected: self.stamp,
            staged: &self.staged,
            new_file_name: NEW_NAME,
        }
    }

    fn replace(
        &self,
        request: ContentReplacement<'_>,
    ) -> Result<ReplacedContent, ContentFileError> {
        replace_with(&self.data, &self.directory, &self.id, request, |_| {
            Err(io::ErrorKind::Unsupported.into())
        })
    }

    fn remove(
        &self,
        path: &str,
        stamp: ContentFileStamp,
    ) -> Result<RemovedContent, ContentFileError> {
        remove_content(
            &self.data,
            &self.directory,
            &self.id,
            path,
            stamp,
            ContentRemoval::Permanent,
        )
    }

    fn backup(&self) -> PathBuf {
        ManagedFile::ReplacedContent {
            file_name: OLD_NAME,
        }
        .path(&self.mods)
    }

    fn set_enabled(&self, path: &str, enabled: bool) -> Result<(), ContentFileError> {
        set_content_enabled(
            &self.data,
            &self.directory,
            &self.id,
            path,
            self.stamp,
            enabled,
        )
    }
}

#[test]
fn enabling_and_disabling_renames_the_same_file() {
    let fixture = Fixture::new();
    let enabled = fixture.mods.join("old.jar");
    fixture.set_enabled(OLD_PATH, true).unwrap();
    assert!(!fixture.old.exists());
    assert_eq!(fs::read(&enabled).unwrap(), b"installed");
    fixture.set_enabled("mods/old.jar", true).unwrap();
    fixture.set_enabled("mods/old.jar", false).unwrap();
    assert!(!enabled.exists());
    assert_eq!(fs::read(&fixture.old).unwrap(), b"installed");
    assert_eq!(
        fixture.old.metadata().unwrap().modified().unwrap(),
        fixture.stamp.modified
    );
}

#[test]
fn toggle_refuses_a_counterpart_collision_or_a_changed_source() {
    let fixture = Fixture::new();
    let occupied = fixture.mods.join("OLD.jar");
    fs::write(&occupied, b"other file").unwrap();
    assert!(matches!(
        fixture.set_enabled(OLD_PATH, true),
        Err(ContentFileError::TargetExists)
    ));
    assert_eq!(fs::read(&occupied).unwrap(), b"other file");
    assert_eq!(fs::read(&fixture.old).unwrap(), b"installed");
    fs::remove_file(occupied).unwrap();
    fs::write(&fixture.old, b"changed").unwrap();
    assert!(matches!(
        fixture.set_enabled(OLD_PATH, true),
        Err(ContentFileError::Changed)
    ));
    assert!(!fixture.mods.join("old.jar").exists());
    assert_eq!(fs::read(&fixture.old).unwrap(), b"changed");
}

#[test]
fn changed_and_invalid_entries_are_preserved() {
    let fixture = Fixture::new();
    let stamp = ContentFileStamp {
        size: 10,
        ..fixture.stamp
    };
    assert!(matches!(
        fixture.remove(OLD_PATH, stamp),
        Err(ContentFileError::Changed)
    ));
    let stamp = ContentFileStamp {
        modified: SystemTime::UNIX_EPOCH,
        ..fixture.stamp
    };
    assert!(matches!(
        fixture.remove(OLD_PATH, stamp),
        Err(ContentFileError::Changed)
    ));
    for path in [
        "mods/sub/mod.jar",
        "mods/../outside.jar",
        "mods/not-a-mod.zip",
        "mods/..",
        "other/old.jar",
    ] {
        assert!(
            matches!(
                fixture.remove(path, fixture.stamp),
                Err(ContentFileError::InvalidPath)
            ),
            "{path}"
        );
    }
    for name in [
        "nested/mod.jar",
        "bad\\mod.jar",
        "CON.jar",
        "new.jar ",
        "new.jar.disabled",
    ] {
        let request = ContentReplacement {
            new_file_name: name,
            ..fixture.request()
        };
        assert!(
            matches!(fixture.replace(request), Err(ContentFileError::InvalidPath)),
            "{name}"
        );
    }
    let request = ContentReplacement {
        staged: &fixture.old,
        ..fixture.request()
    };
    assert!(matches!(
        fixture.replace(request),
        Err(ContentFileError::InvalidPath)
    ));
    assert_eq!(fs::read(&fixture.old).unwrap(), b"installed");
}

#[test]
fn permanent_removal_requires_the_expected_profile() {
    let fixture = Fixture::new();
    let result = remove_content(
        &fixture.data,
        &fixture.directory,
        "different",
        OLD_PATH,
        fixture.stamp,
        ContentRemoval::Permanent,
    );
    assert!(matches!(result, Err(ContentFileError::InstanceChanged)));
    assert!(fixture.old.is_file());
    assert_eq!(
        fixture.remove(OLD_PATH, fixture.stamp).unwrap(),
        RemovedContent::PermanentlyDeleted
    );
    assert!(!fixture.old.exists());
}

#[test]
fn the_replacement_preserves_disabled_state_and_cleans_the_backup() {
    let fixture = Fixture::new();
    let result = fixture.replace(fixture.request()).unwrap();
    assert_eq!(result.relative_path, "mods/new.jar.disabled");
    assert_eq!(result.backup, BackupOutcome::PermanentlyDeleted);
    assert_eq!(
        fs::read(fixture.directory.join(result.relative_path)).unwrap(),
        b"downloaded"
    );
    assert!(!fixture.old.exists());
    assert!(!fixture.backup().exists());
}

#[test]
fn a_failed_promotion_restores_the_old_file() {
    let fixture = Fixture::new();
    fs::remove_file(&fixture.staged).unwrap();
    let error = fixture.replace(fixture.request()).unwrap_err();
    assert!(
        matches!(error, ContentFileError::Io(error) if error.kind() == io::ErrorKind::NotFound)
    );
    assert_eq!(fs::read(&fixture.old).unwrap(), b"installed");
    assert!(!fixture.backup().exists());
}

#[test]
fn destination_and_backup_collisions_keep_all_files_intact() {
    let fixture = Fixture::new();
    let destination = fixture.mods.join("NEW.jar.disabled");
    fs::write(&destination, b"other version").unwrap();
    assert!(matches!(
        fixture.replace(fixture.request()),
        Err(ContentFileError::TargetExists)
    ));
    assert_eq!(fs::read(&destination).unwrap(), b"other version");
    fs::remove_file(&destination).unwrap();

    let backup = fixture.backup();
    fs::write(&backup, b"earlier backup").unwrap();
    assert!(matches!(
        fixture.replace(fixture.request()),
        Err(ContentFileError::TargetExists)
    ));
    assert_eq!(fs::read(&backup).unwrap(), b"earlier backup");
    assert_eq!(fs::read(&fixture.old).unwrap(), b"installed");
    assert_eq!(fs::read(&fixture.staged).unwrap(), b"downloaded");
}

#[test]
fn recycle_failures_keep_the_backup_and_distinguish_unsupported_and_busy() {
    let fixture = Fixture::new();
    let result = replace_with(
        &fixture.data,
        &fixture.directory,
        &fixture.id,
        fixture.request(),
        |_| Err(io::ErrorKind::PermissionDenied.into()),
    )
    .unwrap();
    assert_eq!(
        result.backup,
        BackupOutcome::Kept {
            file_name: format!("{OLD_NAME}.axl-old")
        }
    );
    assert_eq!(fs::read(fixture.backup()).unwrap(), b"installed");
    assert!(matches!(
        recycle_error(io::ErrorKind::Unsupported.into()),
        ContentFileError::RecycleUnsupported
    ));
    assert!(matches!(
        recycle_error(io::ErrorKind::ResourceBusy.into()),
        ContentFileError::InUse
    ));
}

#[cfg(unix)]
#[test]
fn linked_paths_do_not_reach_outside_the_instance() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new();
    let outside = tempfile::tempdir().unwrap();
    let file = outside.path().join(OLD_NAME);
    fs::write(&file, b"outside").unwrap();
    fs::remove_file(&fixture.old).unwrap();
    fs::remove_dir(&fixture.mods).unwrap();
    symlink(outside.path(), &fixture.mods).unwrap();
    assert!(matches!(
        fixture.remove(OLD_PATH, fixture.stamp),
        Err(ContentFileError::InvalidPath)
    ));
    assert_eq!(fs::read(file).unwrap(), b"outside");
}
