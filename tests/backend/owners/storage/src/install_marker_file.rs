// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use std::fs;

#[test]
fn the_marker_is_published_without_leaving_a_staging_file() {
    let install = tempfile::tempdir().unwrap();
    let directory = install.path().join("AXLauncher.app");
    let marker = InstallMarker::new("stable".into(), "installer".into(), 1).unwrap();

    write_install_marker(&marker, &directory).unwrap();

    let path = marker_path(&directory);
    assert_eq!(fs::read(&path).unwrap(), marker.to_bytes().unwrap());
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn a_publication_failure_is_reported_and_leaves_the_target_untouched() {
    let install = tempfile::tempdir().unwrap();
    let occupied = install.path().join("occupied");
    fs::write(&occupied, b"not a directory").unwrap();
    let marker = InstallMarker::new("stable".into(), "installer".into(), 1).unwrap();

    assert!(write_install_marker(&marker, &occupied).is_err());
    assert_eq!(fs::read(&occupied).unwrap(), b"not a directory");
}
