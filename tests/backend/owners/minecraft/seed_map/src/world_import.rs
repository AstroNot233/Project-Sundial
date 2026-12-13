// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use fastnbt::{Value, nbt};
use flate2::{Compression, write::GzEncoder};
use std::io::Write;

fn write_level(folder: &Path, data: Value) {
    let bytes = fastnbt::to_bytes(&nbt!({ "Data": data })).unwrap();
    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    gzip.write_all(&bytes).unwrap();
    std::fs::write(
        ManagedFile::WorldLevelData.path(folder),
        gzip.finish().unwrap(),
    )
    .unwrap();
}

#[test]
fn modern_and_legacy_worlds_yield_seed_name_and_listed_version() {
    let folder = tempfile::tempdir().unwrap();
    write_level(
        folder.path(),
        nbt!({
            "LevelName": "Survival",
            "DataVersion": 3955_i32,
            "Version": { "Name": "1.21.1" },
            "WorldGenSettings": { "seed": -42_i64 },
        }),
    );
    let world = read_world(folder.path()).unwrap();
    let expected = ImportedWorld {
        name: "Survival".into(),
        seed: -42,
        version: Some("1.21.1"),
    };
    assert_eq!(world, expected);
    write_level(
        folder.path(),
        nbt!({ "RandomSeed": 7_i64, "DataVersion": 2230_i32, "Version": { "Name": "1.15.1" } }),
    );
    let legacy = read_world(folder.path()).unwrap();
    assert_eq!((legacy.seed, legacy.version), (7, Some("1.15.2")));
}

#[test]
fn every_data_version_label_is_a_listed_version() {
    for (_, label) in DATA_VERSIONS {
        assert!(super::super::versions().contains(label), "{label}");
    }
}

#[test]
fn a_world_without_a_seed_is_rejected() {
    let folder = tempfile::tempdir().unwrap();
    write_level(folder.path(), nbt!({ "LevelName": "Empty" }));
    let error = read_world(folder.path()).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn metadata_limits_apply_before_and_after_decompression() {
    let raw = [0_u8; 65];
    assert_eq!(read_metadata(raw.as_slice(), 65).unwrap(), raw);
    assert_eq!(
        read_metadata(raw.as_slice(), 64).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );

    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    gzip.write_all(&raw).unwrap();
    let compressed = gzip.finish().unwrap();
    assert_eq!(decompress(&compressed, 65).unwrap(), raw);
    assert_eq!(
        decompress(&compressed, 64).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}
