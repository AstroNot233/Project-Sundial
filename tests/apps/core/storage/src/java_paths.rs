use super::{Disks, Path, PathBuf, WindowsJavaPaths, fixed_drive_root};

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
fn only_non_removable_drive_letter_roots_seed_discovery() {
    let fixed_root = Path::new(r"D:\");
    assert_eq!(
        fixed_drive_root(fixed_root, false).as_deref(),
        Some(fixed_root)
    );
    assert_eq!(fixed_drive_root(fixed_root, true), None);
    for other in [r"D:", r"D:\mount", r"\", r"\\server\share\"] {
        assert_eq!(fixed_drive_root(Path::new(other), false), None);
    }
}

#[test]
fn missing_drives_preserve_other_discovery_locations() {
    let working_directory = std::env::current_dir().unwrap();
    let home = dirs::home_dir().expect("Windows home directory");
    for disks in [Err(sysinfo::Error::Unsupported), Disks::new()] {
        let paths = WindowsJavaPaths::from_disks(disks);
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
