use std::path::{Path, PathBuf};

use super::{WindowsJavaPaths, fixed_drive_root};

#[test]
fn windows_disk_probe_finds_the_system_drive() {
    let windows_directory = PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot"));
    let paths = WindowsJavaPaths::discover();
    assert!(
        paths
            .drives
            .iter()
            .any(|root| windows_directory.starts_with(root)),
        "no drive for {windows_directory:?} in {:?}",
        paths.drives,
    );
}

#[test]
fn rejects_paths_that_are_not_absolute_drive_letter_roots() {
    for other in [r"D:", r"D:\mount", r"\", r"\\server\share\"] {
        assert_eq!(fixed_drive_root(PathBuf::from(other), false), None);
    }
}

#[test]
fn removable_mounts_do_not_seed_windows_java_discovery() {
    let fixed = Path::new(r"D:\");
    let removable = Path::new(r"E:\");
    let paths = WindowsJavaPaths::discover_with(|refresh| {
        assert!(refresh.kind(), "disk kind refresh must be enabled");
        assert!(!refresh.storage());
        assert!(!refresh.io_usage());
        Ok([
            (fixed.to_path_buf(), false),
            (removable.to_path_buf(), true),
        ])
    });
    assert_eq!(paths.drives, [fixed.to_path_buf()]);
    for directory in ["Program Files", "Program Files (x86)"] {
        assert!(paths.exploration_roots.contains(&fixed.join(directory)));
        assert!(!paths.exploration_roots.contains(&removable.join(directory)));
    }
}

#[test]
fn missing_drives_preserve_other_discovery_locations() {
    let working_directory = std::env::current_dir().unwrap();
    let home = dirs::home_dir().expect("Windows home directory");
    for mounts in [Err(sysinfo::Error::Unsupported), Ok([])] {
        let paths = WindowsJavaPaths::discover_with(|_| mounts);
        assert!(paths.drives.is_empty());
        assert_eq!(
            paths.working_directory.as_deref(),
            Some(working_directory.as_path())
        );
        assert!(paths.exploration_roots.contains(&home));
    }
}

// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only
