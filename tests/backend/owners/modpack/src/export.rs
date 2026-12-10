// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::cell::RefCell;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use axlauncher_domain::pack::PackPath;
use axlauncher_spi::LoaderKind;
use serde_json::Value;
use url::Url;
use zip::ZipArchive;

use super::*;
use crate::{ModpackPlugin, PackSource};

const SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
const SHA512: &str = "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f";

struct DirSource {
    root: PathBuf,
}

impl FileSource for DirSource {
    fn open(&mut self, path: &str) -> std::io::Result<Box<dyn Read + '_>> {
        Ok(Box::new(fs::File::open(self.root.join(path))?))
    }
}

fn path(value: &str) -> PackPath {
    PackPath::parse(value).unwrap()
}

fn modrinth_download() -> Url {
    Url::parse("https://cdn.modrinth.com/data/project/versions/version/mod.jar").unwrap()
}

fn listed(modrinth: bool, curseforge: Option<(u32, u32)>) -> ListedFile {
    ListedFile {
        sha1: SHA1.into(),
        sha512: SHA512.into(),
        downloads: modrinth.then(modrinth_download).into_iter().collect(),
        curseforge: curseforge.map(|(project, file)| CurseForgeIds { project, file }),
    }
}

fn file(name: &str, disabled: bool, listed: Option<ListedFile>) -> ExportFile {
    ExportFile {
        path: path(name),
        disabled,
        size: 3,
        listed,
    }
}

fn metadata() -> ExportMetadata {
    ExportMetadata {
        name: "Example".into(),
        version: "1.0.0".into(),
        summary: None,
        author: Some("Tester".into()),
    }
}

fn pack(loader: Option<(LoaderKind, String)>, files: Vec<ExportFile>) -> ExportPack {
    ExportPack {
        metadata: metadata(),
        minecraft: "1.20.1".into(),
        loader,
        files,
    }
}

/// One fixture directory holding the bytes every written entry refers to.
fn fixture(entries: &[&str]) -> (tempfile::TempDir, DirSource) {
    let temporary = tempfile::tempdir().unwrap();
    for entry in entries {
        let target = temporary.path().join(entry);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"abc").unwrap();
    }
    let source = DirSource {
        root: temporary.path().to_path_buf(),
    };
    (temporary, source)
}

fn write_bytes(pack: &ExportPack, format: ExportFormat, source: &mut DirSource) -> Vec<u8> {
    write_bytes_with(pack, format, source, &RefCell::new(Vec::new()))
}

fn write_bytes_with(
    pack: &ExportPack,
    format: ExportFormat,
    source: &mut DirSource,
    samples: &RefCell<Vec<ExportProgress>>,
) -> Vec<u8> {
    let never = || false;
    let mut progress = |sample| samples.borrow_mut().push(sample);
    let mut out = Cursor::new(Vec::new());
    write(&mut out, format, pack, source, &never, &mut progress).unwrap();
    out.into_inner()
}

fn manifest(bytes: &[u8], name: &str) -> Value {
    let mut archive = ZipArchive::new(Cursor::new(bytes.to_vec())).unwrap();
    let mut text = String::new();
    archive
        .by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn entries(bytes: &[u8]) -> Vec<String> {
    let archive = ZipArchive::new(Cursor::new(bytes.to_vec())).unwrap();
    archive
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect()
}

fn stored(directory: &Path, bytes: &[u8]) -> PathBuf {
    let path = directory.join("pack.mrpack");
    fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn the_modrinth_manifest_lists_catalog_files_and_bundles_the_rest() {
    let (_temporary, mut source) = fixture(&["mods/a.jar", "mods/b.jar", "config/x.txt"]);
    let pack = pack(
        Some((LoaderKind::Fabric, "0.17.0".into())),
        vec![
            file("mods/a.jar", false, Some(listed(true, None))),
            file("mods/b.jar", false, None),
            file("config/x.txt", false, None),
        ],
    );
    let bytes = write_bytes(&pack, ExportFormat::Modrinth, &mut source);
    let index = manifest(&bytes, "modrinth.index.json");
    assert_eq!(index["formatVersion"], 1);
    assert_eq!(index["game"], "minecraft");
    assert_eq!(index["name"], "Example");
    assert_eq!(index["versionId"], "1.0.0");
    assert_eq!(index["dependencies"]["minecraft"], "1.20.1");
    assert_eq!(index["dependencies"]["fabric-loader"], "0.17.0");
    let files = index["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["path"], "mods/a.jar");
    assert_eq!(files[0]["hashes"]["sha1"], SHA1);
    assert_eq!(files[0]["fileSize"], 3);
    assert_eq!(
        files[0]["downloads"][0],
        "https://cdn.modrinth.com/data/project/versions/version/mod.jar"
    );
    let names = entries(&bytes);
    assert!(names.contains(&"overrides/mods/b.jar".to_owned()));
    assert!(names.contains(&"overrides/config/x.txt".to_owned()));
    assert_eq!(names.last().unwrap(), "modrinth.index.json");
}

#[test]
fn a_written_modrinth_pack_is_read_back_by_the_plugin() {
    let (temporary, mut source) = fixture(&["mods/a.jar", "mods/b.jar", "config/x.txt"]);
    let pack = pack(
        Some((LoaderKind::Quilt, "0.24.0".into())),
        vec![
            file("mods/a.jar", false, Some(listed(true, None))),
            file("mods/b.jar", false, None),
            file("config/x.txt", false, None),
        ],
    );
    let bytes = write_bytes(&pack, ExportFormat::Modrinth, &mut source);
    let inspected = ModpackPlugin::builtin()
        .inspect(&stored(temporary.path(), &bytes))
        .unwrap();
    assert_eq!(inspected.source(), PackSource::Modrinth);
    assert_eq!(inspected.name(), "Example");
    assert_eq!(inspected.version(), "1.0.0");
    assert_eq!(inspected.game().minecraft(), "1.20.1");
    assert_eq!(
        inspected.game().loader(),
        Some((LoaderKind::Quilt, "0.24.0"))
    );
    assert_eq!(inspected.bundled_count(), 2);
}

#[test]
fn a_disabled_catalog_file_is_listed_under_its_disabled_name() {
    let (temporary, mut source) = fixture(&["mods/c.jar.disabled"]);
    let pack = pack(
        Some((LoaderKind::Fabric, "0.17.0".into())),
        vec![file("mods/c.jar", true, Some(listed(true, None)))],
    );
    let bytes = write_bytes(&pack, ExportFormat::Modrinth, &mut source);
    let index = manifest(&bytes, "modrinth.index.json");
    assert_eq!(index["files"][0]["path"], "mods/c.jar.disabled");
    let inspected = ModpackPlugin::builtin()
        .inspect(&stored(temporary.path(), &bytes))
        .unwrap();
    assert_eq!(inspected.bundled_count(), 0);
    assert_eq!(inspected.required_count(), 1);
}

#[test]
fn the_curseforge_manifest_marks_disabled_listed_files_optional() {
    let (temporary, mut source) = fixture(&["mods/x.jar", "mods/y.jar.disabled", "mods/z.jar"]);
    let pack = pack(
        Some((LoaderKind::Forge, "47.4.0".into())),
        vec![
            file("mods/x.jar", false, Some(listed(false, Some((2, 3))))),
            file("mods/y.jar", true, Some(listed(false, Some((4, 5))))),
            file("mods/z.jar", false, None),
        ],
    );
    let bytes = write_bytes(&pack, ExportFormat::CurseForge, &mut source);
    let manifest = manifest(&bytes, "manifest.json");
    assert_eq!(manifest["manifestType"], "minecraftModpack");
    assert_eq!(manifest["manifestVersion"], 1);
    assert_eq!(manifest["overrides"], "overrides");
    assert_eq!(manifest["minecraft"]["version"], "1.20.1");
    assert_eq!(manifest["minecraft"]["modLoaders"][0]["id"], "forge-47.4.0");
    assert_eq!(manifest["minecraft"]["modLoaders"][0]["primary"], true);
    assert_eq!(manifest["files"][0]["projectID"], 2);
    assert_eq!(manifest["files"][0]["fileID"], 3);
    assert_eq!(manifest["files"][0]["required"], true);
    assert_eq!(manifest["files"][1]["required"], false);
    let names = entries(&bytes);
    assert!(names.contains(&"overrides/mods/z.jar".to_owned()));
    assert_eq!(names.last().unwrap(), "manifest.json");
    let inspected = ModpackPlugin::builtin()
        .inspect(&stored(temporary.path(), &bytes))
        .unwrap();
    assert_eq!(inspected.source(), PackSource::CurseForge);
    assert_eq!(inspected.required_count(), 1);
    assert_eq!(inspected.bundled_count(), 1);
    assert_eq!(inspected.optional_files().len(), 1);
}

#[test]
fn a_curseforge_entry_is_bundled_when_its_path_cannot_be_expressed() {
    let (temporary, mut source) = fixture(&["mods/nested/x.jar"]);
    let pack = pack(
        None,
        vec![file(
            "mods/nested/x.jar",
            false,
            Some(listed(false, Some((7, 8)))),
        )],
    );
    let bytes = write_bytes(&pack, ExportFormat::CurseForge, &mut source);
    let manifest = manifest(&bytes, "manifest.json");
    assert!(manifest["files"].as_array().unwrap().is_empty());
    assert!(entries(&bytes).contains(&"overrides/mods/nested/x.jar".to_owned()));
    let inspected = ModpackPlugin::builtin()
        .inspect(&stored(temporary.path(), &bytes))
        .unwrap();
    assert_eq!(inspected.bundled_count(), 1);
}

#[test]
fn a_repeated_curseforge_id_is_bundled_instead_of_repeated() {
    let (temporary, mut source) = fixture(&["mods/a.jar", "mods/b.jar"]);
    let pack = pack(
        None,
        vec![
            file("mods/a.jar", false, Some(listed(false, Some((9, 10))))),
            file("mods/b.jar", false, Some(listed(false, Some((9, 10))))),
        ],
    );
    let bytes = write_bytes(&pack, ExportFormat::CurseForge, &mut source);
    let manifest = manifest(&bytes, "manifest.json");
    assert_eq!(manifest["files"].as_array().unwrap().len(), 1);
    assert!(entries(&bytes).contains(&"overrides/mods/b.jar".to_owned()));
    let inspected = ModpackPlugin::builtin()
        .inspect(&stored(temporary.path(), &bytes))
        .unwrap();
    assert_eq!(inspected.bundled_count(), 1);
}

#[test]
fn a_loader_version_stored_with_its_game_version_is_normalized() {
    let (_temporary, mut source) = fixture(&["mods/a.jar"]);
    let stored_version = pack(
        Some((LoaderKind::NeoForge, "1.20.1-47.1.106".into())),
        vec![file("mods/a.jar", false, Some(listed(true, None)))],
    );
    let index = manifest(
        &write_bytes(&stored_version, ExportFormat::Modrinth, &mut source),
        "modrinth.index.json",
    );
    assert_eq!(index["dependencies"]["neoforge"], "47.1.106");

    let bare_version = pack(
        Some((LoaderKind::NeoForge, "47.1.106".into())),
        vec![file("mods/a.jar", false, Some(listed(false, Some((1, 2)))))],
    );
    let manifest = manifest(
        &write_bytes(&bare_version, ExportFormat::CurseForge, &mut source),
        "manifest.json",
    );
    assert_eq!(
        manifest["minecraft"]["modLoaders"][0]["id"],
        "neoforge-1.20.1-47.1.106"
    );
}

#[test]
fn a_vanilla_curseforge_pack_writes_no_loader_entry() {
    let (temporary, mut source) = fixture(&["mods/a.jar"]);
    let pack = pack(
        None,
        vec![file("mods/a.jar", false, Some(listed(false, Some((1, 2)))))],
    );
    let bytes = write_bytes(&pack, ExportFormat::CurseForge, &mut source);
    let manifest = manifest(&bytes, "manifest.json");
    assert!(
        manifest["minecraft"]["modLoaders"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let inspected = ModpackPlugin::builtin()
        .inspect(&stored(temporary.path(), &bytes))
        .unwrap();
    assert_eq!(inspected.game().loader(), None);
}

#[test]
fn an_unsupported_loader_is_rejected() {
    let (_temporary, mut source) = fixture(&["mods/a.jar"]);
    let pack = pack(
        Some((LoaderKind::OptiFine, "1.0".into())),
        vec![file("mods/a.jar", false, Some(listed(true, None)))],
    );
    let mut out = Cursor::new(Vec::new());
    let never = || false;
    let mut progress = |_| {};
    let error = write(
        &mut out,
        ExportFormat::Modrinth,
        &pack,
        &mut source,
        &never,
        &mut progress,
    )
    .unwrap_err();
    assert!(matches!(error, ExportError::UnsupportedLoader(_)));
}

#[test]
fn an_empty_pack_is_rejected() {
    let (_temporary, mut source) = fixture(&[]);
    let mut out = Cursor::new(Vec::new());
    let never = || false;
    let mut progress = |_| {};
    assert!(matches!(
        write(
            &mut out,
            ExportFormat::Modrinth,
            &pack(None, Vec::new()),
            &mut source,
            &never,
            &mut progress
        )
        .unwrap_err(),
        ExportError::NoFiles
    ));
}

#[test]
fn two_files_at_one_destination_are_rejected() {
    let (_temporary, mut source) = fixture(&["mods/a.jar"]);
    let pack = pack(
        None,
        vec![
            file("mods/a.jar", false, Some(listed(true, None))),
            file("mods/a.jar", false, None),
        ],
    );
    let mut out = Cursor::new(Vec::new());
    let never = || false;
    let mut progress = |_| {};
    assert!(matches!(
        write(
            &mut out,
            ExportFormat::Modrinth,
            &pack,
            &mut source,
            &never,
            &mut progress
        )
        .unwrap_err(),
        ExportError::Conflict(_)
    ));
}

#[test]
fn a_listed_file_needs_a_source_and_both_digests() {
    let (_temporary, mut source) = fixture(&["mods/a.jar"]);
    let mut broken = listed(true, None);
    broken.downloads.clear();
    let pack = pack(None, vec![file("mods/a.jar", false, Some(broken))]);
    let mut out = Cursor::new(Vec::new());
    let never = || false;
    let mut progress = |_| {};
    assert!(matches!(
        write(
            &mut out,
            ExportFormat::Modrinth,
            &pack,
            &mut source,
            &never,
            &mut progress
        )
        .unwrap_err(),
        ExportError::Invalid(_)
    ));
}

#[test]
fn a_curseforge_entry_outside_a_content_folder_is_bundled() {
    let (temporary, mut source) = fixture(&["config/a.jar"]);
    let pack = pack(
        None,
        vec![file(
            "config/a.jar",
            false,
            Some(listed(false, Some((1, 2)))),
        )],
    );
    let bytes = write_bytes(&pack, ExportFormat::CurseForge, &mut source);
    let manifest = manifest(&bytes, "manifest.json");
    assert!(manifest["files"].as_array().unwrap().is_empty());
    assert!(entries(&bytes).contains(&"overrides/config/a.jar".to_owned()));
    let inspected = ModpackPlugin::builtin()
        .inspect(&stored(temporary.path(), &bytes))
        .unwrap();
    assert_eq!(inspected.bundled_count(), 1);
}

#[test]
fn cancellation_stops_the_write() {
    let (_temporary, mut source) = fixture(&["mods/a.jar"]);
    let pack = pack(None, vec![file("mods/a.jar", false, None)]);
    let mut out = Cursor::new(Vec::new());
    let cancelled = || true;
    let mut progress = |_| {};
    assert!(matches!(
        write(
            &mut out,
            ExportFormat::Modrinth,
            &pack,
            &mut source,
            &cancelled,
            &mut progress
        )
        .unwrap_err(),
        ExportError::Cancelled
    ));
}

#[test]
fn progress_counts_every_bundled_file_and_byte() {
    let (_temporary, mut source) = fixture(&["mods/a.jar", "config/x.txt"]);
    let pack = pack(
        None,
        vec![
            file("mods/a.jar", false, None),
            file("config/x.txt", false, None),
        ],
    );
    let samples = RefCell::new(Vec::new());
    let _ = write_bytes_with(&pack, ExportFormat::Modrinth, &mut source, &samples);
    let samples = samples.into_inner();
    let last = samples.last().unwrap();
    assert_eq!(last.written_files, 2);
    assert_eq!(last.total_files, 2);
    assert_eq!(last.written_bytes, 6);
    assert_eq!(last.total_bytes, 6);
}

#[test]
fn compressed_containers_are_stored_and_text_is_deflated() {
    let (_temporary, mut source) = fixture(&["mods/a.jar", "config/x.txt"]);
    let pack = pack(
        None,
        vec![
            file("mods/a.jar", false, None),
            file("config/x.txt", false, None),
        ],
    );
    let bytes = write_bytes(&pack, ExportFormat::Modrinth, &mut source);
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let stored = archive
        .by_name("overrides/mods/a.jar")
        .unwrap()
        .compression();
    assert_eq!(stored, zip::CompressionMethod::Stored);
    let deflated = archive
        .by_name("overrides/config/x.txt")
        .unwrap()
        .compression();
    assert_eq!(deflated, zip::CompressionMethod::Deflated);
}

#[test]
fn a_disabled_override_keeps_its_suffix() {
    let (temporary, mut source) = fixture(&["mods/d.jar.disabled"]);
    let pack = pack(None, vec![file("mods/d.jar", true, None)]);
    let bytes = write_bytes(&pack, ExportFormat::Modrinth, &mut source);
    assert!(entries(&bytes).contains(&"overrides/mods/d.jar.disabled".to_owned()));
    let inspected = ModpackPlugin::builtin()
        .inspect(&stored(temporary.path(), &bytes))
        .unwrap();
    assert_eq!(inspected.bundled_count(), 1);
}
