// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;

use super::*;

#[test]
fn an_unsupported_recycle_bin_allows_permanent_removal() {
    let fixture = tempfile::tempdir().unwrap();
    let directory = fixture.path().join("instance");
    fs::create_dir(&directory).unwrap();
    fs::write(directory.join("world"), b"save").unwrap();

    let result = finish_removal(&directory, Err(io::ErrorKind::Unsupported.into())).unwrap();

    assert_eq!(result, FolderRemoval::PermanentlyDeleted);
    assert!(!directory.exists());
}

#[test]
fn permission_errors_do_not_trigger_permanent_removal() {
    let fixture = tempfile::tempdir().unwrap();
    let result = finish_removal(fixture.path(), Err(io::ErrorKind::PermissionDenied.into()));

    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    assert!(fixture.path().is_dir());
}

#[test]
fn an_unsupported_recycle_bin_preserves_the_file() {
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().join("mod.jar");
    fs::write(&path, b"mod").unwrap();
    let error =
        recycle_regular_file(&path, |_| Err(io::ErrorKind::Unsupported.into())).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    assert_eq!(fs::read(&path).unwrap(), b"mod");
}

#[test]
fn recycling_a_file_refuses_directory_entries() {
    let fixture = tempfile::tempdir().unwrap();
    let error = recycle_regular_file(fixture.path(), |_| panic!("directory passed to recycler"))
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn permanent_removal_unlinks_the_file() {
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().join("mod.jar");
    fs::write(&path, b"mod").unwrap();
    remove_file_permanently(&path).unwrap();
    assert!(!path.exists());
}

#[cfg(windows)]
#[test]
fn sharing_violations_are_reported_as_resource_busy() {
    use windows_sys::Win32::UI::Shell::COPYENGINE_E_SHARING_VIOLATION_SRC;

    let error = trash::Error::Os {
        code: COPYENGINE_E_SHARING_VIOLATION_SRC,
        description: "sharing violation".into(),
    };
    assert_eq!(
        recycle_error(error, Path::new("mod.jar")).kind(),
        io::ErrorKind::ResourceBusy
    );
    for code in [32, 33] {
        let error = classify_file_removal(io::Error::from_raw_os_error(code));
        assert_eq!(error.kind(), io::ErrorKind::ResourceBusy);
    }
}
