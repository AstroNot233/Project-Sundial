// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use axlauncher_download_spi::{DownloadFailure, DownloadJob, ExtraDigest, FileDownloader};
use axlauncher_modpack::{InstallPlan, ModpackPlugin, PlanOptions};
use axlauncher_network_spi::{FetchError, Network};
use axlauncher_state::profile::{Game, ProfileFolderName, StagedProfile, discover};
use axlauncher_storage::{DataDir, DataPath};

use super::{
    Cancellation, ManualFilePrompt, ModpackPackState, StagedPack, download_remaining,
    supply_manual_files, test_zip as zip,
};
use crate::desktop::curseforge::DesktopCurseForge;

fn fixture(root: &Path, files: &[(&str, u64)]) -> InstallPlan {
    let archive = root.join("fixture.mrpack");
    let mut zip = zip::ZipWriter::new(File::create(&archive).unwrap());
    zip.start_file(
        "modrinth.index.json",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    let files = files.iter().map(|(file, size)| format!(r#"{{"path":"mods/{file}",
        "fileSize":{size},"downloads":["https://cdn.modrinth.com/data/{file}"],
        "hashes":{{"sha1":"a9993e364706816aba3e25717850c26c9cd0d89d",
        "sha512":"ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"}}}}"#)).collect::<Vec<_>>().join(",");
    write!(
        zip,
        r#"{{"formatVersion":1,"game":"minecraft","name":"Fixture","versionId":"1",
        "dependencies":{{"minecraft":"1.20.1"}},"files":[{files}]}}"#
    )
    .unwrap();
    zip.start_file(
        "overrides/config/bundled.txt",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    zip.write_all(b"pack override").unwrap();
    zip.finish().unwrap();
    let pack = ModpackPlugin::builtin().inspect(&archive).unwrap();
    futures::executor::block_on(pack.plan(
        &BTreeSet::new(),
        PlanOptions::default(),
        &DesktopCurseForge,
    ))
    .unwrap()
}

#[test]
fn native_pack_overrides_stay_in_the_private_stage_until_installation() {
    use crate::desktop::installation::MinecraftPackSource;
    use crate::desktop::settings::{SettingsRequest, bootstrap::load_startup_with_events};
    use axlauncher_storage::{GameDir, GameLayout};

    let temp = tempfile::tempdir().unwrap();
    let plan = fixture(temp.path(), &[]);
    let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
    let directory = temp.path().join("minecraft");
    fs::create_dir(&directory).unwrap();
    let lifecycle = crate::desktop::events::DesktopLifecycle::start().unwrap();
    let (_, client) = load_startup_with_events(data.clone(), &lifecycle.events());
    let committed = futures::executor::block_on(
        client
            .unwrap()
            .submit(SettingsRequest::AddMinecraftRoot(directory)),
    )
    .unwrap()
    .unwrap();
    let settings = committed.payload().snapshot();
    let root = settings.minecraft_roots().next().unwrap();
    let source = MinecraftPackSource {
        provider: "Modrinth".into(),
        project_id: None,
        version_id: "1".into(),
        file_name: Some("fixture.mrpack".into()),
    };
    let owner = test_owner(&lifecycle.events());
    let mut pack = StagedPack::new(
        plan,
        &data,
        &lifecycle.events(),
        Some((root, "Fixture", source)),
        owner.stages(),
    )
    .unwrap();
    pack.prepare(&BTreeMap::new(), 1, &Cancellation::default(), &|_| {})
        .unwrap();
    let staged = pack.staging.directory().to_owned();
    assert_eq!(
        fs::read(staged.join("config/bundled.txt")).unwrap(),
        b"pack override"
    );
    let game = GameDir::new(
        root.path(),
        GameLayout::Minecraft {
            launcher_cache: data.path(DataPath::Cache).to_owned(),
        },
    );
    assert!(!game.versions().join("Fixture").exists());
    drop(pack);
    assert!(!staged.exists());
}

#[test]
fn successive_manual_attempts_keep_the_staged_files_and_check_the_pinned_digest() {
    let temp = tempfile::tempdir().unwrap();
    let plan = fixture(temp.path(), &[("pending.jar", 3)]);
    let instances = temp.path().join("profiles");
    let staging = StagedProfile::new(&instances).unwrap();
    let kept = staging.directory().join("already-downloaded.jar");
    fs::write(&kept, b"keep").unwrap();
    let input = temp.path().join("supplied.jar");
    let local = BTreeMap::from([(String::from("mods/pending.jar"), input.clone())]);
    let pending = vec![ManualFilePrompt {
        path: "mods/pending.jar".into(),
        url: String::new(),
        reason: None,
    }];

    fs::write(&input, b"bad").unwrap();
    let pending = supply_manual_files(pending, &plan, staging.directory(), &local);
    assert_eq!(pending[0].reason(), Some("SHA-1 mismatch"));
    assert!(!staging.directory().join("mods/pending.jar").exists());

    fs::write(&input, b"abc").unwrap();
    assert!(supply_manual_files(pending, &plan, staging.directory(), &local).is_empty());
    assert_eq!(
        fs::read(staging.directory().join("mods/pending.jar")).unwrap(),
        b"abc"
    );
    assert_eq!(fs::read(kept).unwrap(), b"keep");
    assert!(discover(&instances).instances.is_empty());
}

#[test]
fn publishing_to_a_new_folder_keeps_the_pack_name_and_preserves_conflicting_directories() {
    let root = tempfile::tempdir().unwrap();
    let plan = fixture(root.path(), &[]);
    let data = DataDir::isolated(root.path()).unwrap();
    let instances = data.path(DataPath::Profiles);
    let lifecycle = crate::desktop::events::DesktopLifecycle::start().unwrap();
    let pack = StagedPack::new(
        plan,
        &data,
        &lifecycle.events(),
        None,
        test_owner(&lifecycle.events()).stages(),
    )
    .unwrap();
    let collision = instances.join("Fixture");
    fs::create_dir(&collision).unwrap();
    let folder = ProfileFolderName::new("Fixture").unwrap();
    let game = Game::new("1.20.1");
    fs::write(pack.staging.directory().join("prepared"), b"pack content").unwrap();

    assert!(folder.check_available(instances).is_err());
    assert!(pack.publish(&game, "1.20.1", &folder).is_err());
    assert_eq!(fs::read_dir(&collision).unwrap().count(), 0);
    assert!(discover(instances).instances.is_empty());

    let folder = ProfileFolderName::new("My modpack save").unwrap();
    let directory = pack.publish(&game, "1.20.1", &folder).unwrap();
    assert_eq!(directory, instances.join("My modpack save"));
    assert_eq!(
        fs::read(directory.join("prepared")).unwrap(),
        b"pack content"
    );
    let profiles = discover(instances);
    assert_eq!(profiles.instances.len(), 1);
    assert_eq!(profiles.instances[0].profile.instance.name, "Fixture");
}

#[test]
fn modpack_folders_must_be_portable_and_outside_launcher_namespaces() {
    for name in [
        "",
        "   ",
        "../Fixture",
        "a/b",
        "NUL.cfg",
        "CONIN$",
        "Pack.",
        ".Profile-Lock-test",
        ".STAGING-pack",
    ] {
        assert!(ProfileFolderName::new(name).is_err(), "{name:?}");
    }
    assert!(ProfileFolderName::new(&"a".repeat(256)).is_err());
    assert!(ProfileFolderName::new("整合包 1.0").is_ok());
}

struct FileServer<'a> {
    unreachable: Option<&'a str>,
    calls: RefCell<Vec<String>>,
}

impl Network for FileServer<'_> {
    async fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        let file = url.rsplit('/').next().unwrap();
        self.calls.borrow_mut().push(file.into());
        if self.unreachable == Some(file) {
            return Err(FetchError::Fatal("file unavailable".into()));
        }
        Ok(b"abc".to_vec())
    }
}

#[test]
fn retry_only_requests_failed_pack_downloads() {
    let temp = tempfile::tempdir().unwrap();
    let plan = fixture(temp.path(), &[("first.jar", 3), ("second.jar", 3)]);
    let data = DataDir::isolated(temp.path()).unwrap();
    let lifecycle = crate::desktop::events::DesktopLifecycle::start().unwrap();
    let mut pack = StagedPack::new(
        plan,
        &data,
        &lifecycle.events(),
        None,
        test_owner(&lifecycle.events()).stages(),
    )
    .unwrap();
    let cancellation = Cancellation::default();
    let first = FileServer {
        unreachable: Some("first.jar"),
        calls: RefCell::default(),
    };
    let result = futures::executor::block_on(download_remaining(
        &mut pack,
        &axlauncher_download_engine::Direct(&first),
        1,
        &cancellation,
        &|_| {},
    ));
    assert!(result.unwrap_err().contains("mods/first.jar"));
    assert_eq!(
        fs::read(pack.staging.directory().join("mods/second.jar")).unwrap(),
        b"abc"
    );

    let retry = FileServer {
        unreachable: None,
        calls: RefCell::default(),
    };
    futures::executor::block_on(download_remaining(
        &mut pack,
        &axlauncher_download_engine::Direct(&retry),
        1,
        &cancellation,
        &|_| {},
    ))
    .unwrap();
    assert_eq!(retry.calls.into_inner(), ["first.jar"]);
    assert!(pack.remaining.is_empty());
    assert!(discover(data.path(DataPath::Profiles)).instances.is_empty());
}

#[test]
fn downloads_largest_first_and_reports_processed_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let plan = fixture(
        temp.path(),
        &[
            ("small.jar", 3),
            ("largest.jar", u64::MAX),
            ("medium.jar", 9),
        ],
    );
    let data = DataDir::isolated(temp.path()).unwrap();
    let lifecycle = crate::desktop::events::DesktopLifecycle::start().unwrap();
    let mut pack = StagedPack::new(
        plan,
        &data,
        &lifecycle.events(),
        None,
        test_owner(&lifecycle.events()).stages(),
    )
    .unwrap();
    let cancellation = Cancellation::default();
    let server = FileServer {
        unreachable: Some("medium.jar"),
        calls: RefCell::default(),
    };
    let states = RefCell::new(Vec::new());
    let result = futures::executor::block_on(download_remaining(
        &mut pack,
        &axlauncher_download_engine::Direct(&server),
        1,
        &cancellation,
        &|state| {
            states.borrow_mut().push(state);
        },
    ));
    assert!(result.is_err());
    assert_eq!(
        server.calls.into_inner(),
        ["largest.jar", "medium.jar", "small.jar"]
    );
    let states = states.into_inner();
    assert_eq!(states.len(), 4);
    assert!(matches!(
        states[0],
        ModpackPackState::Downloading {
            processed: 0,
            total: 3,
            done_bytes: 0,
            total_bytes: u64::MAX
        }
    ));
    assert!(matches!(
        states[3],
        ModpackPackState::Downloading {
            processed: 3,
            total: 3,
            done_bytes: u64::MAX,
            total_bytes: u64::MAX
        }
    ));
}

#[test]
fn processed_bytes_include_failed_downloads_with_known_sizes() {
    let temp = tempfile::tempdir().unwrap();
    let plan = fixture(temp.path(), &[("failed.jar", 10), ("success.jar", 3)]);
    let data = DataDir::isolated(temp.path()).unwrap();
    let lifecycle = crate::desktop::events::DesktopLifecycle::start().unwrap();
    let mut pack = StagedPack::new(
        plan,
        &data,
        &lifecycle.events(),
        None,
        test_owner(&lifecycle.events()).stages(),
    )
    .unwrap();
    let cancellation = Cancellation::default();
    let server = FileServer {
        unreachable: Some("failed.jar"),
        calls: RefCell::default(),
    };
    let states = RefCell::new(Vec::new());
    let result = futures::executor::block_on(download_remaining(
        &mut pack,
        &axlauncher_download_engine::Direct(&server),
        1,
        &cancellation,
        &|state| states.borrow_mut().push(state),
    ));
    assert!(result.is_err());
    let states = states.into_inner();
    assert!(matches!(
        states[1],
        ModpackPackState::Downloading {
            processed: 1,
            total: 2,
            done_bytes: 10,
            total_bytes: 13
        }
    ));
    assert!(matches!(
        states[2],
        ModpackPackState::Downloading {
            processed: 2,
            total: 2,
            done_bytes: 13,
            total_bytes: 13
        }
    ));
    assert_eq!(pack.remaining.len(), 1);
}

struct BlockingDownloader;

impl FileDownloader for BlockingDownloader {
    async fn download(
        &self,
        _: DownloadJob<'_>,
        _: Option<ExtraDigest>,
    ) -> Result<(), DownloadFailure> {
        std::future::pending().await
    }
}

#[test]
fn cancellation_stops_pending_pack_downloads() {
    let temp = tempfile::tempdir().unwrap();
    let plan = fixture(temp.path(), &[("blocked.jar", 3)]);
    let data = DataDir::isolated(temp.path()).unwrap();
    let lifecycle = crate::desktop::events::DesktopLifecycle::start().unwrap();
    let mut pack = StagedPack::new(
        plan,
        &data,
        &lifecycle.events(),
        None,
        test_owner(&lifecycle.events()).stages(),
    )
    .unwrap();
    let cancellation = Cancellation::default();
    cancellation.cancel();
    let result = futures::executor::block_on(download_remaining(
        &mut pack,
        &BlockingDownloader,
        1,
        &cancellation,
        &|_| {},
    ));
    assert_eq!(result.unwrap_err(), "Modpack installation cancelled.");
}

fn test_owner(
    events: &crate::desktop::events::DesktopEvents,
) -> crate::desktop::downloads::TaskOwner {
    use crate::desktop::downloads::{DownloadTaskKind, StageKind};
    events
        .download_center()
        .begin(
            DownloadTaskKind::Modpack,
            "Fixture",
            &[
                StageKind::PackFiles,
                StageKind::ManualFiles,
                StageKind::Overrides,
            ],
        )
        .unwrap()
}
