// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use axlauncher_modpack::{ModpackPlugin, PackSource};
use axlauncher_spi::LoaderKind;
use axlauncher_state::profile::{self, Game};
use axlauncher_storage::{DataDir, DataPath};
use futures::executor::block_on;
use zip::ZipArchive;

use super::*;
use crate::desktop::events::DesktopLifecycle;
use crate::desktop::instance_discovery::discover_root;
use crate::desktop::instance_model::{Instance, InstanceRoot};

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
        let events = lifecycle.events();
        let client = ModpackClient::new(&events);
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

    fn request(
        &self,
        format: ModpackExportFormat,
        include_player_data: bool,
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
            destination,
            include_player_data,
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
        include_player_data: bool,
    ) -> Result<ModpackExportResult, ModpackExportError> {
        let mut cancellation = ModpackExportCancellation::default();
        self.export_with(format, include_player_data, &mut cancellation)
    }

    fn export_with(
        &self,
        format: ModpackExportFormat,
        include_player_data: bool,
        cancellation: &mut ModpackExportCancellation,
    ) -> Result<ModpackExportResult, ModpackExportError> {
        let destination = self.destination();
        block_on(self.client.export(
            self.request(format, include_player_data, destination),
            cancellation,
        ))
    }
}

#[test]
fn only_flat_content_archives_are_eligible_for_catalog_lookup() {
    let archive = |path: &str, disk: &str| {
        super::identify::content_archive(
            &axlauncher_domain::pack::PackPath::parse(path).unwrap(),
            disk,
        )
    };
    assert!(archive("mods/a.jar", "mods/a.jar"));
    assert!(archive("mods/a.jar", "mods/a.jar.disabled"));
    assert!(archive("resourcepacks/x.zip", "resourcepacks/x.zip"));
    assert!(archive("shaderpacks/x.zip", "shaderpacks/x.zip.disabled"));
    assert!(!archive("mods/sub/a.jar", "mods/sub/a.jar"));
    assert!(!archive("config/a.jar", "config/a.jar"));
    assert!(!archive("mods/x.txt", "mods/x.txt"));
}

fn entries(path: &Path) -> Vec<String> {
    let archive = ZipArchive::new(File::open(path).unwrap()).unwrap();
    archive
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect()
}

const FILES: [(&str, &str); 6] = [
    ("mods/a.jar", "a"),
    ("mods/b.jar.disabled", "b"),
    ("config/x.txt", "c"),
    ("saves/level.dat", "d"),
    ("options.txt", "e"),
    ("logs/latest.log", "f"),
];

#[test]
fn exporting_a_workspace_instance_writes_a_readable_archive() {
    let fixture = Fixture::new(&FILES);
    let result = fixture
        .export(ModpackExportFormat::Modrinth, false)
        .unwrap();
    assert_eq!(result.listed, 0);
    assert_eq!(result.bundled, 3);
    assert_eq!(result.skipped, 0);
    assert!(result.path.exists());
    let names = entries(&result.path);
    assert!(names.contains(&"overrides/mods/a.jar".to_owned()));
    assert!(names.contains(&"overrides/mods/b.jar.disabled".to_owned()));
    assert!(names.contains(&"overrides/config/x.txt".to_owned()));
    assert!(!names.iter().any(|name| name.contains("saves/")));
    assert!(!names.iter().any(|name| name.contains("options.txt")));
    assert!(!names.iter().any(|name| name.contains("logs/")));
    assert!(!names.iter().any(|name| name.contains(".axlprofile")));
    let pack = ModpackPlugin::builtin().inspect(&result.path).unwrap();
    assert_eq!(pack.source(), PackSource::Modrinth);
    assert_eq!(pack.name(), "Example");
    assert_eq!(pack.version(), "1.0.0");
    assert_eq!(pack.game().minecraft(), "1.21.1");
    assert_eq!(pack.game().loader(), Some((LoaderKind::Fabric, "0.17.0")));
    assert_eq!(pack.bundled_count(), 3);
}

#[test]
fn player_data_is_written_only_when_requested() {
    let fixture = Fixture::new(&FILES);
    let result = fixture.export(ModpackExportFormat::Modrinth, true).unwrap();
    let names = entries(&result.path);
    assert!(names.contains(&"overrides/saves/level.dat".to_owned()));
    assert!(names.contains(&"overrides/options.txt".to_owned()));
    assert_eq!(result.bundled, 5);
}

#[test]
fn a_disabled_copy_of_an_included_file_is_skipped() {
    let fixture = Fixture::new(&[
        ("mods/a.jar", "a"),
        ("mods/a.jar.disabled", "a"),
        ("config/x.txt", "c"),
    ]);
    let result = fixture
        .export(ModpackExportFormat::Modrinth, false)
        .unwrap();
    assert_eq!(result.bundled, 2);
    let names = entries(&result.path);
    assert!(names.contains(&"overrides/mods/a.jar".to_owned()));
    assert!(!names.iter().any(|name| name.ends_with(".disabled")));
    assert!(
        result
            .warnings
            .iter()
            .any(|warning| warning.contains("disabled"))
    );
}

#[test]
fn pending_lookups_follow_the_format_that_still_lacks_an_identity() {
    use super::identify::{Hashed, Identity, Needs, pending_files};

    let hashed = |name: &str| Hashed {
        path: axlauncher_domain::pack::PackPath::parse(name).unwrap(),
        disabled: false,
        sha1: "a9993e364706816aba3e25717850c26c9cd0d89d".parse().unwrap(),
        sha512: String::new(),
        size: 3,
        archive: true,
        fingerprint: Some(7),
    };
    let files = [hashed("mods/a.jar"), hashed("mods/b.jar")];
    let identities = [
        Some(Identity {
            modrinth: None,
            curseforge: Some(axlauncher_modpack::export::CurseForgeIds {
                project: 2,
                file: 3,
            }),
        }),
        None,
    ];
    let (modern, forgeable) = pending_files(
        &identities,
        &files,
        Needs {
            modrinth: true,
            curseforge: false,
        },
    );
    assert_eq!(modern.len(), 2);
    assert!(forgeable.is_empty());
    let (modern, forgeable) = pending_files(
        &identities,
        &files,
        Needs {
            modrinth: false,
            curseforge: true,
        },
    );
    assert!(modern.is_empty());
    assert_eq!(forgeable.len(), 1);
}

#[test]
fn a_curseforge_export_writes_its_manifest() {
    let fixture = Fixture::new(&FILES);
    let destination = fixture.destination();
    let result = block_on(fixture.client.export(
        fixture.request(ModpackExportFormat::CurseForge, false, destination),
        &mut ModpackExportCancellation::default(),
    ))
    .unwrap();
    assert!(entries(&result.path).contains(&"manifest.json".to_owned()));
    let pack = ModpackPlugin::builtin().inspect(&result.path).unwrap();
    assert_eq!(pack.source(), PackSource::CurseForge);
    assert_eq!(pack.bundled_count(), 3);
}

#[test]
fn a_destination_inside_the_launcher_data_is_rejected() {
    let fixture = Fixture::new(&FILES);
    let destination = fixture.directory.join("example.mrpack");
    let mut cancellation = ModpackExportCancellation::default();
    let error = block_on(fixture.client.export(
        fixture.request(ModpackExportFormat::Modrinth, false, destination),
        &mut cancellation,
    ))
    .unwrap_err();
    assert!(matches!(error, ModpackExportError::Preparation(_)));
}

#[test]
fn a_cancelled_export_reports_cancellation() {
    let fixture = Fixture::new(&FILES);
    let mut cancellation = ModpackExportCancellation::default();
    cancellation.cancel();
    let error = fixture
        .export_with(ModpackExportFormat::Modrinth, false, &mut cancellation)
        .unwrap_err();
    assert!(matches!(
        error,
        ModpackExportError::Pack(pack_export::ExportError::Cancelled)
    ));
}

#[test]
fn a_cancelled_export_after_hashing_still_reports_cancellation() {
    let fixture = Fixture::new(&FILES);
    let mut cancellation = ModpackExportCancellation::default();
    let request = fixture.request(ModpackExportFormat::Modrinth, false, fixture.destination());
    let result = block_on(fixture.client.export(request, &mut cancellation));
    assert!(result.is_ok());
    cancellation.cancel();
    let error = fixture
        .export_with(ModpackExportFormat::Modrinth, false, &mut cancellation)
        .unwrap_err();
    assert!(error.is_cancelled(), "{error}");
}

#[test]
fn an_instance_without_files_fails_before_writing() {
    let fixture = Fixture::new(&[]);
    let error = fixture
        .export(ModpackExportFormat::Modrinth, false)
        .unwrap_err();
    assert!(matches!(
        error,
        ModpackExportError::Pack(pack_export::ExportError::NoFiles)
    ));
    assert!(!fixture.destination().exists());
}
