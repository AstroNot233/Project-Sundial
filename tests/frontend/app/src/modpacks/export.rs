// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn metadata(name: &str, version: &str) -> ModpackExportMetadata {
    ModpackExportMetadata {
        name: name.into(),
        version: version.into(),
        summary: None,
        author: None,
    }
}

#[test]
fn a_suggested_name_uses_the_format_extension() {
    let metadata = metadata("My Pack", "1.0.0");
    assert_eq!(
        suggested_name(&metadata, ModpackExportFormat::Modrinth),
        "My Pack-1.0.0.mrpack"
    );
    assert_eq!(
        suggested_name(&metadata, ModpackExportFormat::CurseForge),
        "My Pack-1.0.0.zip"
    );
}

#[test]
fn an_unsafe_pack_name_is_replaced() {
    let metadata = metadata("a/b:c|d", "1");
    assert_eq!(
        suggested_name(&metadata, ModpackExportFormat::Modrinth),
        "a-b-c-d-1.mrpack"
    );
}

#[test]
fn an_empty_pack_name_falls_back_to_a_stem() {
    let metadata = metadata(" .. ", "");
    assert_eq!(
        suggested_name(&metadata, ModpackExportFormat::CurseForge),
        "pack-pack.zip"
    );
}

#[path = "export/dialog_tests.rs"]
mod dialog_tests;
