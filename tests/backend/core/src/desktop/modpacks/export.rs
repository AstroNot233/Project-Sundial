// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use axlauncher_content_index::{
    Cache, CacheRow, Channel, ContentIndex, ContentPath, FileRecord, FileStamp, Lookup, Sha1,
    VersionRecord, hash_file, unix_nanos,
};
use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};
use axlauncher_modpack::{ModpackPlugin, PackSource};
use axlauncher_spi::LoaderKind;
use axlauncher_state::profile::{self, Game};
use axlauncher_storage::{DataDir, DataPath, ManagedFile};
use futures::executor::block_on;
use serde_json::Value;
use zip::ZipArchive;

use super::*;
use crate::desktop::events::DesktopLifecycle;
use crate::desktop::instance_discovery::discover_root;
use crate::desktop::instance_model::{Instance, InstanceRoot};

/// Keeps a seeded cache row outside the content cache's racy window.
const CACHE_LAG_NS: i64 = 10_000_000_000;
const SHA512: &str = "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f";
const MODRINTH_CDN: &str = "https://cdn.modrinth.com/data/project/versions/version/a.jar";

struct Fixture {
    client: ModpackClient,
    _lifecycle: DesktopLifecycle,
    data: DataDir,
    root: tempfile::TempDir,
    directory: PathBuf,
}

impl Fixture {
    fn new(files: &[(&str, &str)]) -> Self {
        let root = tempfile::tempdir().unwrap();
        let data = DataDir::isolated(root.path().join("launcher")).unwrap();
        let lifecycle = DesktopLifecycle::start().unwrap();
        let client = ModpackClient::new(&lifecycle.events());
        let directory = profile::create(
            data.path(DataPath::Profiles),
            "Example",
            Game::new("1.21.1").with_loader("fabric", Some("0.17.0".into())),
        )
        .unwrap();
        for (name, content) in files {
            let path = directory.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, content).unwrap();
        }
        Self {
            client,
            _lifecycle: lifecycle,
            data,
            root,
            directory,
        }
    }

    fn instance(&self) -> Instance {
        discover_root(&self.data, &InstanceRoot::Workspace)
            .instances
            .into_iter()
            .next()
            .expect("one discovered instance")
    }

    fn snapshot(&self) -> ModpackExportSnapshot {
        let data = crate::desktop::data::DataRoot(self.data.clone());
        block_on(self.client.export_snapshot(data, self.instance())).unwrap()
    }

    fn request(
        &self,
        format: ModpackExportFormat,
        files: &[&str],
        destination: PathBuf,
    ) -> ModpackExportRequest {
        ModpackExportRequest::new(
            crate::desktop::data::DataRoot(self.data.clone()),
            self.instance(),
            format,
            ModpackExportMetadata {
                name: "Example".into(),
                version: "1.0.0".into(),
                summary: None,
                author: Some("Tester".into()),
            },
            files.iter().map(|file| (*file).to_owned()),
            destination,
        )
    }

    fn destination(&self) -> PathBuf {
        let directory = self.root.path().join("out");
        fs::create_dir_all(&directory).unwrap();
        directory.join("example.mrpack")
    }

    fn export(
        &self,
        format: ModpackExportFormat,
        files: &[&str],
    ) -> Result<ModpackExportResult, ModpackExportError> {
        let mut cancellation = ModpackExportCancellation::default();
        self.export_with(format, files, &mut cancellation)
    }

    fn export_with(
        &self,
        format: ModpackExportFormat,
        files: &[&str],
        cancellation: &mut ModpackExportCancellation,
    ) -> Result<ModpackExportResult, ModpackExportError> {
        let request = self.request(format, files, self.destination());
        block_on(self.client.export(request, cancellation))
    }

    /// Records what a content refresh leaves behind for one CurseForge file.
    fn refresh_as_curseforge(&self, name: &str, project: u32, file: u32) {
        let version = VersionRef::new(Platform::CurseForge, file);
        let project = ProjectRef::new(Platform::CurseForge, project);
        self.refresh_as(name, version, project, |_| Vec::new());
    }

    /// Records what a content refresh leaves behind for one Modrinth file.
    fn refresh_as_modrinth(&self, name: &str) {
        let version = VersionRef::new(Platform::Modrinth, "version");
        let project = ProjectRef::new(Platform::Modrinth, "project");
        self.refresh_as(name, version, project, |sha1| {
            vec![FileRecord {
                sha1,
                sha512: Some(SHA512.into()),
                url: Some(MODRINTH_CDN.into()),
            }]
        });
    }

    fn refresh_as(
        &self,
        name: &str,
        version: VersionRef,
        project: ProjectRef,
        files: impl FnOnce(Sha1) -> Vec<FileRecord>,
    ) {
        let path = self.directory.join(name);
        let metadata = fs::metadata(&path).unwrap();
        let mtime_ns = metadata.modified().ok().and_then(unix_nanos).unwrap();
        let sha1 = hash_file(&path, || false).unwrap().sha1;
        let rows = BTreeMap::from([(
            ContentPath::new(name.to_owned()).unwrap(),
            CacheRow {
                stamp: FileStamp {
                    size: metadata.len(),
                    mtime_ns,
                },
                sha1: Some(sha1.clone()),
            },
        )]);
        let cache = ManagedFile::InstanceContentCache.path(&self.directory);
        Cache::default()
            .save(&cache, &rows, mtime_ns + CACHE_LAG_NS, false)
            .unwrap();
        let platform = version.platform().unwrap();
        let record = VersionRecord {
            reference: version,
            project,
            label: "1.0".into(),
            channel: Channel::Release,
            published_at: 1,
            primary_sha1: Some(sha1.clone()),
            file_name: Some(name.rsplit('/').next().unwrap().to_owned()),
            loaders: vec!["fabric".into()],
            game_versions: vec!["1.21.1".into()],
            dependencies: Vec::new(),
            files: files(sha1.clone()),
        };
        let lookup = Lookup {
            sha1,
            platform,
            version: Some(record.reference.clone()),
        };
        let index = ContentIndex::new(&self.data);
        let session = index.session().unwrap();
        session.store(&[record], &[], &[lookup], &[]).unwrap();
    }
}

fn entries(path: &Path) -> Vec<String> {
    let archive = ZipArchive::new(File::open(path).unwrap()).unwrap();
    archive
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect()
}

fn manifest(path: &Path, name: &str) -> Value {
    let mut archive = ZipArchive::new(File::open(path).unwrap()).unwrap();
    serde_json::from_reader(archive.by_name(name).unwrap()).unwrap()
}

const FILES: [(&str, &str); 7] = [
    ("mods/a.jar", "a"),
    ("mods/b.jar.disabled", "b"),
    ("config/x.txt", "c"),
    ("saves/World/level.dat", "d"),
    ("options.txt", "e"),
    ("logs/latest.log", "f"),
    ("resourcepacks/pack.zip", "g"),
];

const SELECTED: [&str; 3] = ["mods/a.jar", "mods/b.jar.disabled", "config/x.txt"];

#[path = "export/snapshot_tests.rs"]
mod snapshot_tests;

#[test]
fn exporting_a_selection_writes_only_the_chosen_files() {
    let fixture = Fixture::new(&FILES);
    let result = fixture
        .export(ModpackExportFormat::Modrinth, &SELECTED)
        .unwrap();
    assert_eq!(result.listed, 0);
    assert_eq!(result.bundled, 3);
    assert_eq!(result.skipped, 0);
    let names = entries(&result.path);
    assert!(names.contains(&"overrides/mods/a.jar".to_owned()));
    assert!(names.contains(&"overrides/mods/b.jar.disabled".to_owned()));
    assert!(names.contains(&"overrides/config/x.txt".to_owned()));
    assert!(!names.iter().any(|name| name.contains("saves/")));
    assert!(!names.iter().any(|name| name.contains("options.txt")));
    assert!(!names.iter().any(|name| name.contains(".axlprofile")));
    let pack = ModpackPlugin::builtin().inspect(&result.path).unwrap();
    assert_eq!(pack.source(), PackSource::Modrinth);
    assert_eq!(pack.name(), "Example");
    assert_eq!(pack.game().minecraft(), "1.21.1");
    assert_eq!(pack.game().loader(), Some((LoaderKind::Fabric, "0.17.0")));
}

#[test]
fn protected_and_vanished_selections_are_skipped_with_a_warning() {
    let fixture = Fixture::new(&FILES);
    let result = fixture
        .export(
            ModpackExportFormat::Modrinth,
            &["config/x.txt", "logs/latest.log", "mods/gone.jar"],
        )
        .unwrap();
    assert_eq!(result.bundled, 1);
    assert!(
        !entries(&result.path)
            .iter()
            .any(|name| name.contains("logs/"))
    );
    assert!(
        result
            .warnings
            .iter()
            .any(|warning| warning.starts_with("2 selected files"))
    );
}

#[test]
fn a_disabled_copy_of_an_included_file_is_skipped() {
    let fixture = Fixture::new(&[("mods/a.jar", "a"), ("mods/a.jar.disabled", "a")]);
    let result = fixture
        .export(
            ModpackExportFormat::Modrinth,
            &["mods/a.jar", "mods/a.jar.disabled"],
        )
        .unwrap();
    assert_eq!(result.bundled, 1);
    assert!(
        !entries(&result.path)
            .iter()
            .any(|name| name.ends_with(".disabled"))
    );
    assert!(
        result
            .warnings
            .iter()
            .any(|warning| warning.contains("disabled"))
    );
}

#[test]
fn a_curseforge_export_lists_files_the_content_index_identifies() {
    let fixture = Fixture::new(&FILES);
    fixture.refresh_as_curseforge("mods/a.jar", 200, 300);
    let request = fixture.request(
        ModpackExportFormat::CurseForge,
        &SELECTED,
        fixture.destination(),
    );
    let result = block_on(
        fixture
            .client
            .export(request, &mut ModpackExportCancellation::default()),
    )
    .unwrap();
    assert_eq!(result.listed, 1);
    let manifest = manifest(&result.path, "manifest.json");
    assert_eq!(manifest["files"][0]["projectID"], 200);
    assert_eq!(manifest["files"][0]["fileID"], 300);
    let names = entries(&result.path);
    assert!(!names.contains(&"overrides/mods/a.jar".to_owned()));
    assert!(names.contains(&"overrides/config/x.txt".to_owned()));
    let pack = ModpackPlugin::builtin().inspect(&result.path).unwrap();
    assert_eq!(pack.source(), PackSource::CurseForge);
}

#[test]
fn a_modrinth_export_lists_files_from_the_content_index_alone() {
    let fixture = Fixture::new(&FILES);
    fixture.refresh_as_modrinth("mods/a.jar");
    let result = fixture
        .export(ModpackExportFormat::Modrinth, &SELECTED)
        .unwrap();
    assert_eq!(result.listed, 1);
    let index = manifest(&result.path, "modrinth.index.json");
    let file = &index["files"][0];
    assert_eq!(file["path"], "mods/a.jar");
    assert_eq!(file["downloads"][0], MODRINTH_CDN);
    assert_eq!(file["hashes"]["sha512"], SHA512);
    assert_eq!(file["fileSize"], 1);
    assert!(!entries(&result.path).contains(&"overrides/mods/a.jar".to_owned()));
}

#[test]
fn a_file_changed_after_the_refresh_is_bundled_instead_of_listed() {
    let fixture = Fixture::new(&FILES);
    fixture.refresh_as_curseforge("mods/a.jar", 200, 300);
    fs::write(fixture.directory.join("mods/a.jar"), "changed").unwrap();
    let result = fixture
        .export(ModpackExportFormat::CurseForge, &SELECTED)
        .unwrap();
    assert_eq!(result.listed, 0);
    assert!(entries(&result.path).contains(&"overrides/mods/a.jar".to_owned()));
}

#[test]
fn a_destination_inside_the_launcher_data_is_rejected() {
    let fixture = Fixture::new(&FILES);
    let destination = fixture.directory.join("example.mrpack");
    let request = fixture.request(ModpackExportFormat::Modrinth, &SELECTED, destination);
    let error = block_on(
        fixture
            .client
            .export(request, &mut ModpackExportCancellation::default()),
    )
    .unwrap_err();
    assert!(matches!(error, ModpackExportError::Preparation(_)));
}

#[test]
fn a_cancelled_export_reports_cancellation() {
    let fixture = Fixture::new(&FILES);
    let mut cancellation = ModpackExportCancellation::default();
    cancellation.cancel();
    let error = fixture
        .export_with(ModpackExportFormat::Modrinth, &SELECTED, &mut cancellation)
        .unwrap_err();
    assert!(error.is_cancelled(), "{error}");
}

#[test]
fn an_empty_selection_fails_before_writing() {
    let fixture = Fixture::new(&FILES);
    let error = fixture
        .export(ModpackExportFormat::Modrinth, &[])
        .unwrap_err();
    assert!(matches!(
        error,
        ModpackExportError::Pack(pack_export::ExportError::NoFiles)
    ));
    assert!(!fixture.destination().exists());
}
