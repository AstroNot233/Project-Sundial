// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::test_tempfile as tempfile;
use axlauncher_install::processors::ProcessorError;
use std::collections::BTreeMap;
use std::io::Write;

fn target() -> Target {
    Target {
        os: "windows".into(),
        arch: "x86_64".into(),
    }
}

/// Writes a jar with only a manifest, which is all the tool reader needs.
fn synthetic_jar(path: &Path, main_class: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
    let file = std::fs::File::create(path).expect("jar");
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file(MANIFEST, options).expect("manifest");
    zip.write_all(format!("Main-Class: {main_class}\r\n").as_bytes())
        .expect("write");
    zip.finish().expect("finish");
}

#[test]
fn a_tool_without_a_manifest_is_reported_rather_than_run() {
    let root = tempfile::tempdir().expect("temp");
    let jar = root.path().join("tool.jar");
    std::fs::write(&jar, b"not a jar").expect("jar");

    let error = read_main_class(&jar).expect_err("unreadable");
    assert!(matches!(error, ProcessorError::ToolUnreadable { .. }));
}

#[test]
fn a_tool_who_jars_manifest_is_found() {
    let root = tempfile::tempdir().expect("temp");
    let jar = root.path().join("tool.jar");
    synthetic_jar(&jar, "net.example.Tool");

    assert_eq!(read_main_class(&jar).expect("main"), "net.example.Tool");
}

#[test]
fn the_classpath_appends_the_tool_when_the_profile_omits_it() {
    let root = tempfile::tempdir().expect("temp");
    let libraries = root.path().join("libraries");
    let tool = libraries.join("net/example/tool/1/tool-1.jar");
    synthetic_jar(&tool, "net.example.Tool");

    let processor = Processor {
        jar: "net.example:tool:1".into(),
        classpath: Vec::new(),
        args: Vec::new(),
        outputs: BTreeMap::new(),
        sides: None,
    };

    let game = GameDir::new(root.path(), axlauncher_storage::GameLayout::Axolotl);
    let version = serde_json::from_str(r#"{"id":"fixture"}"#).unwrap();
    let files = ProcessorFiles::new(&game, &version, "fixture", None);
    let classpath = processor_classpath(&files, &tool, &processor, &target()).expect("classpath");

    assert_eq!(classpath, tool.as_os_str());
}
