// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn only_a_real_workspace_beside_the_executable_selects_portable_mode() {
    let root = tempfile::tempdir().unwrap();
    let local = root.path().join("local data");
    let executable = root.path().join("axlauncher.exe");
    let portable = root.path().join(".axolotl");
    assert!(
        portable_launcher(&executable, &local, &local)
            .unwrap()
            .is_none()
    );

    fs::write(&portable, b"not a directory").unwrap();
    assert!(portable_launcher(&executable, &local, &local).is_err());
    fs::remove_file(&portable).unwrap();

    fs::create_dir(&portable).unwrap();
    let paths = portable_launcher(&executable, &local, &local)
        .unwrap()
        .unwrap();
    assert_eq!(paths.mode(), RunMode::Portable);
    assert_eq!(paths.identity(), portable);
    assert_eq!(
        paths.path(crate::DataPath::Cache),
        local.join("AXLauncher/cache")
    );
}

#[test]
fn an_executable_in_the_installed_data_directory_stays_installed() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("AXLauncher");
    fs::create_dir_all(data.join(".axolotl")).unwrap();
    let data = dunce::canonicalize(data).unwrap();
    assert!(
        portable_launcher(&data.join("axlauncher.exe"), root.path(), root.path())
            .unwrap()
            .is_none()
    );
}
