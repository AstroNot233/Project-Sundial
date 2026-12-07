use axlauncher_storage::{DataDir, DirectoryDocument, Document};
use std::fs;

use serde_json::json;

use super::*;
use crate::{
    javas,
    profile::{self, Game, Profile},
};

fn manifest(directory: &Path) -> Value {
    serde_json::from_slice(&fs::read(DirectoryDocument::Profile.path(directory)).unwrap()).unwrap()
}

fn fixture(root: &Path) -> (PathBuf, String) {
    let directory = profile::create(root, "Original", Game::new("1.21.11")).unwrap();
    let id = profile::read(&directory).unwrap().unwrap().id().to_owned();
    (directory, id)
}

#[test]
fn rename_preserves_other_profile_fields_and_the_local_java_binding() {
    let root = tempfile::tempdir().unwrap();
    let (directory, id) = fixture(root.path());
    let path = DirectoryDocument::Profile.path(&directory);
    let mut before = manifest(&directory);
    before["id"] = id.to_uppercase().into();
    before["memory"] = json!({"maximum_mib": 15});
    before["instance"]["future"] = json!({"keep": true});
    before["game"]["future"] = json!(42);
    before["custom"] = json!(["keep"]);
    let mut original = before.clone();
    original["content"] = json!({"files": {}});
    fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    javas::update(&data, |catalog| {
        catalog.set_profile_preference(&id, Some(root.path().join("java")));
    })
    .unwrap();
    let store = data.document(Document::JavaCatalog);
    let catalog = fs::read(&store).unwrap();

    let renamed =
        rename_if_current(&directory, &id, "Original", "  Duplicate / 雪  ", || true).unwrap();
    assert_eq!(renamed.id(), id);
    assert_eq!(renamed.game().unwrap().effective_version(), Some("1.21.11"));
    assert_eq!(renamed.instance.name, "Duplicate / 雪");
    before["instance"]["name"] = json!("Duplicate / 雪");
    assert_eq!(manifest(&directory), before);
    assert_eq!(fs::read(store).unwrap(), catalog);
}

#[test]
fn renaming_a_folder_moves_the_instance_and_keeps_its_uuid_and_files() {
    let root = tempfile::tempdir().unwrap();
    let paths = DataDir::isolated(root.path()).unwrap();
    let instances = paths.path(DataPath::Profiles);
    let (directory, id) = fixture(instances);
    let mut before = manifest(&directory);
    before["instance"]["extra"] = json!(true);
    fs::write(
        DirectoryDocument::Profile.path(&directory),
        serde_json::to_vec(&before).unwrap(),
    )
    .unwrap();
    fs::write(directory.join("save.dat"), b"player data").unwrap();
    let folder = ProfileFolderName::new("New name").unwrap();

    let moved = rename_with_folder_if_current(
        &paths,
        &directory,
        &id,
        "Original",
        "New name",
        &folder,
        || true,
    )
    .unwrap();

    assert_eq!(moved, instances.join("New name"));
    assert!(!directory.exists());
    assert_eq!(fs::read(moved.join("save.dat")).unwrap(), b"player data");
    assert_eq!(profile::read(&moved).unwrap().unwrap().id(), id);
    before["instance"]["name"] = json!("New name");
    assert_eq!(manifest(&moved), before);
}

#[test]
fn an_occupied_rename_destination_is_rejected_before_committing() {
    let root = tempfile::tempdir().unwrap();
    let paths = DataDir::isolated(root.path()).unwrap();
    let instances = paths.path(DataPath::Profiles);
    let (directory, id) = fixture(instances);
    let destination = instances.join("Other");
    fs::create_dir(&destination).unwrap();
    let folder = ProfileFolderName::new("Other").unwrap();

    let result = rename_with_folder_if_current(
        &paths,
        &directory,
        &id,
        "Original",
        "Other",
        &folder,
        || panic!("the conflict must be checked first"),
    );

    assert!(result.is_err());
    assert_eq!(manifest(&directory)["instance"]["name"], "Original");
    assert_eq!(fs::read_dir(destination).unwrap().count(), 0);
}

#[test]
fn a_late_folder_collision_restores_the_original_marker() {
    let root = tempfile::tempdir().unwrap();
    let paths = DataDir::isolated(root.path()).unwrap();
    let instances = paths.path(DataPath::Profiles);
    let (directory, id) = fixture(instances);
    let marker = DirectoryDocument::Profile.path(&directory);
    let original = fs::read(&marker).unwrap();
    let destination = instances.join("Taken");
    let folder = ProfileFolderName::new("Taken").unwrap();

    let result = rename_with_folder_if_current(
        &paths,
        &directory,
        &id,
        "Original",
        "Taken",
        &folder,
        || {
            fs::create_dir(&destination).unwrap();
            true
        },
    );

    assert!(result.is_err());
    assert_eq!(fs::read(marker).unwrap(), original);
    assert_eq!(fs::read_dir(destination).unwrap().count(), 0);
}

#[test]
fn a_case_only_rename_updates_the_spelling_on_disk() {
    let root = tempfile::tempdir().unwrap();
    let paths = DataDir::isolated(root.path()).unwrap();
    let instances = paths.path(DataPath::Profiles);
    let (original, id) = fixture(instances);
    let directory = instances.join("MyPack");
    fs::rename(original, &directory).unwrap();
    let folder = ProfileFolderName::new("mypack").unwrap();

    let renamed = rename_with_folder_if_current(
        &paths,
        &directory,
        &id,
        "Original",
        "mypack",
        &folder,
        || true,
    )
    .unwrap();

    let found = profile::discover(instances);
    assert_eq!(found.instances.len(), 1);
    assert_eq!(found.instances[0].directory.file_name().unwrap(), "mypack");
    assert_eq!(found.instances[0].directory, renamed);
    assert_eq!(found.instances[0].profile.id(), id);
}

#[cfg(windows)]
#[test]
fn replacing_an_instance_with_a_junction_before_commit_leaves_the_target_untouched() {
    let root = tempfile::tempdir().unwrap();
    let paths = DataDir::isolated(root.path()).unwrap();
    let instances = paths.path(DataPath::Profiles);
    let (directory, id) = fixture(instances);
    let outside = root.path().join("outside");
    let folder = ProfileFolderName::new("Renamed").unwrap();
    let link_name = directory.file_name().unwrap();
    let result = rename_with_folder_if_current(
        &paths,
        &directory,
        &id,
        "Original",
        "Renamed",
        &folder,
        || {
            fs::rename(&directory, &outside).unwrap();
            let junction = std::process::Command::new("cmd.exe")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(link_name)
                .arg(&outside)
                .current_dir(instances)
                .output()
                .unwrap();
            assert!(junction.status.success(), "{:?}", junction.stderr);
            true
        },
    );

    assert!(result.is_err());
    assert!(is_link(&fs::symlink_metadata(&directory).unwrap()));
    assert_eq!(manifest(&outside)["instance"]["name"], "Original");
    assert!(!instances.join("Renamed").exists());

    let moved_link = instances.join("moved link");
    move_instance_folder(&directory, &moved_link).unwrap();
    assert!(is_link(&fs::symlink_metadata(moved_link).unwrap()));
    assert_eq!(manifest(&outside)["instance"]["name"], "Original");
}

#[test]
fn a_heap_write_observes_the_latest_other_fields_and_rejects_stale_overrides() {
    let root = tempfile::tempdir().unwrap();
    let (directory, id) = fixture(root.path());
    let heap = MaximumHeap::new(2048).unwrap();
    rename_if_current(&directory, &id, "Original", "New name", || true).unwrap();
    let updated = set_memory_if_current(&directory, &id, None, Some(heap), || true).unwrap();
    assert_eq!(updated.memory(), Some(heap));
    assert_eq!(updated.instance.name, "New name");
    let before = manifest(&directory);
    assert!(matches!(
        set_memory_if_current(&directory, &id, None, None, || panic!("not committing")),
        Err(ProfileUpdateError::ChangedField(_))
    ));
    assert!(matches!(
        rename_if_current(&directory, &id, "Original", "Stale", || panic!(
            "not committing"
        )),
        Err(ProfileUpdateError::ChangedField(_))
    ));
    assert_eq!(manifest(&directory), before);
    set_memory_if_current(&directory, &id, Some(heap), None, || true).unwrap();
    assert!(manifest(&directory).get("memory").is_none());
}

#[test]
fn invalid_cancelled_replaced_and_unowned_profiles_are_not_written() {
    let root = tempfile::tempdir().unwrap();
    let (directory, id) = fixture(root.path());
    let path = DirectoryDocument::Profile.path(&directory);
    let before = fs::read(&path).unwrap();
    assert!(rename_if_current(&directory, &id, "Original", "x\ny", || true).is_err());
    assert!(matches!(
        rename_if_current(&directory, &id, "Original", "OK", || false),
        Err(ProfileUpdateError::Cancelled)
    ));
    assert_eq!(fs::read(&path).unwrap(), before);

    let replacement = Profile::new("Original", Some(Game::new("1.21.11")));
    profile::save(&directory, &replacement).unwrap();
    let before = fs::read(&path).unwrap();
    assert!(matches!(
        rename_if_current(&directory, &id, "Original", "Wrong UUID", || true),
        Err(ProfileUpdateError::ChangedProfile(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
    let mut other = manifest(&directory);
    other["schema_version"] = json!(2);
    let before = serde_json::to_vec(&other).unwrap();
    fs::write(&path, &before).unwrap();
    assert!(matches!(
        rename_if_current(
            &directory,
            replacement.id(),
            "Original",
            "Read only",
            || true
        ),
        Err(ProfileUpdateError::Read(
            DiscoveryError::UnsupportedSchema { found: 2, .. }
        ))
    ));
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn an_atomic_write_error_keeps_the_original_marker() {
    let root = tempfile::tempdir().unwrap();
    let (directory, id) = fixture(root.path());
    let path = DirectoryDocument::Profile.path(&directory);
    let old = fs::read(&path).unwrap();
    let mut blocked = path.as_os_str().to_owned();
    blocked.push(".tmp");
    fs::create_dir(Path::new(&blocked)).unwrap();
    assert!(matches!(
        rename_if_current(&directory, &id, "Original", "Not saved", || true),
        Err(ProfileUpdateError::Write(ProfileWriteError::Write { .. }))
    ));
    assert_eq!(fs::read(path).unwrap(), old);
}
