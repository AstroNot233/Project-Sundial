// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

static COUNTER: AtomicU32 = AtomicU32::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "axlauncher-install-marker-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("temp directory");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!("Could not remove {}: {error}", self.0.display());
        }
    }
}

/// The install directory the tests populate: a bundle root on macOS, a plain
/// directory elsewhere, matching the rule the launcher applies.
fn install_root(parent: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        parent.join("AXLauncher.app")
    }
    #[cfg(not(target_os = "macos"))]
    {
        parent.to_path_buf()
    }
}

fn executable_for(install: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        install.join("Contents/MacOS/axlauncher")
    }
    #[cfg(not(target_os = "macos"))]
    {
        install.join("axlauncher")
    }
}

#[test]
fn install_marker_round_trips_at_the_fixed_location() {
    let install = TempDir::new();
    let directory = install_root(&install.0);
    let executable = executable_for(&directory);
    assert_eq!(InstallMarker::read_for_exe(&executable).unwrap(), None);
    let marker = InstallMarker::new("stable".into(), "installer".into(), 1_786_000_000).unwrap();
    let path = marker_path(&directory);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, marker.to_bytes().unwrap()).unwrap();
    assert_eq!(
        InstallMarker::read_for_exe(&executable).unwrap(),
        Some(marker)
    );

    fs::write(
        &path,
        br#"{"schema_version":0,"channel":"stable","installer_kind":"installer","installed_at":1}"#,
    )
    .unwrap();
    assert_eq!(
        InstallMarker::read_for_exe(&executable).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert!(InstallMarker::new("".into(), "installer".into(), 1).is_err());
    assert!(InstallMarker::new("stable".into(), "installer".into(), 0).is_err());
}

#[test]
fn wire_bytes_keep_the_declaration_order_and_compact_json() {
    let marker = InstallMarker::new("stable".into(), "installer".into(), 1_786_000_000).unwrap();
    assert_eq!(
        marker.to_bytes().unwrap(),
        br#"{"schema_version":1,"channel":"stable","installer_kind":"installer","installed_at":1786000000}"#
    );
}

#[test]
fn the_public_constants_match_the_shared_wire_contract() {
    assert_eq!(FILE_NAME, ".axolotl-install.json");
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(MAX_BYTES, 4096);
}

#[test]
fn the_read_cap_accepts_exactly_the_limit_and_rejects_one_more_byte() {
    let install = TempDir::new();
    let directory = install_root(&install.0);
    let path = marker_path(&directory);
    let executable = executable_for(&directory);
    let marker = InstallMarker::new("stable".into(), "installer".into(), 1).unwrap();
    let mut bytes = marker.to_bytes().unwrap();
    bytes.resize(MAX_BYTES as usize, b' ');
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, &bytes).unwrap();
    assert_eq!(
        InstallMarker::read_for_exe(&executable).unwrap(),
        Some(marker)
    );

    bytes.push(b' ');
    fs::write(&path, &bytes).unwrap();
    assert_eq!(
        InstallMarker::read_for_exe(&executable).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn a_missing_marker_is_absent_and_a_directory_is_invalid() {
    let install = TempDir::new();
    let directory = install_root(&install.0);
    let executable = executable_for(&directory);
    assert_eq!(InstallMarker::read_for_exe(&executable).unwrap(), None);
    fs::create_dir_all(marker_path(&directory)).unwrap();
    assert_eq!(
        InstallMarker::read_for_exe(&executable).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn the_install_directory_follows_the_platform_path_rule() {
    let root = TempDir::new();
    #[cfg(target_os = "macos")]
    {
        let bundle = root.0.join("AXLauncher.app");
        let executable = bundle.join("Contents/MacOS/axlauncher");
        assert_eq!(install_directory(&executable).unwrap(), bundle);
        assert_eq!(
            marker_path(&bundle),
            bundle.join("Contents/Resources").join(FILE_NAME)
        );
        let outside = root.0.join("AXLauncher/Contents/MacOS/axlauncher");
        assert_eq!(
            install_directory(&outside).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
    #[cfg(not(target_os = "macos"))]
    {
        let executable = root.0.join("axlauncher");
        assert_eq!(install_directory(&executable).unwrap(), root.0);
        assert_eq!(marker_path(&root.0), root.0.join(FILE_NAME));
        assert_eq!(
            install_directory(Path::new("")).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
}
