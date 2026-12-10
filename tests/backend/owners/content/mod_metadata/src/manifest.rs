// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use std::io::{Cursor, Write};

fn archive(entries: &[(&str, &str)]) -> Cursor<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap()
}

#[test]
fn fabric_quilt_and_forge_descriptors_preserve_ids_versions_and_mixins() {
    let jar = archive(&[
        (
            "fabric.mod.json",
            r#"{"id":"fabric-example","version":"1.2","mixins":["one.json",{"config":"two.json"}]}"#,
        ),
        (
            "quilt.mod.json",
            r#"{"quilt_loader":{"id":"quilt-example","version":"2","metadata":{"name":"Example"}},"mixin":"quilt.json"}"#,
        ),
        (
            "META-INF/mods.toml",
            "[[mods]]\nmodId = 'first'\nversion = '3'\n[[mods]]\nmodId = 'second'",
        ),
        (
            "META-INF/MANIFEST.MF",
            "Manifest-Version: 1.0\r\nMixinConfigs: forge.\r\n json\r\n",
        ),
    ]);
    let mods = read_manifest(jar).unwrap();
    assert_eq!(mods.len(), 4);
    assert_eq!(mods[0].id, "fabric-example");
    assert!(mods[0].mixin_configs.contains(&"two.json".to_owned()));
    assert_eq!(mods[1].name.as_deref(), Some("Example"));
    assert!(mods[2].mixin_configs.contains(&"forge.json".to_owned()));
    assert_eq!(mods[3].id, "second");
}

#[test]
fn oversized_descriptors_are_skipped_and_malformed_descriptors_report_errors() {
    let oversized = "x".repeat(MAX_DESCRIPTOR as usize + 1);
    assert!(
        read_manifest(archive(&[("fabric.mod.json", &oversized)]))
            .unwrap()
            .is_empty()
    );
    assert!(read_manifest(archive(&[("fabric.mod.json", "{")])).is_err());
}
