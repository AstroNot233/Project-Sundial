use super::*;

#[test]
fn install_marker_round_trips_at_the_fixed_location() {
    let install = tempfile::tempdir().unwrap();
    let directory = install.path().join("AXLauncher.app");
    #[cfg(target_os = "macos")]
    let executable = directory.join("Contents/MacOS/axlauncher");
    #[cfg(not(target_os = "macos"))]
    let executable = directory.join("axlauncher");
    assert_eq!(InstallMarker::read_for_exe(&executable).unwrap(), None);
    let marker = InstallMarker::new("stable".into(), "installer".into(), 1_786_000_000).unwrap();
    marker.write_to_install_dir(&directory).unwrap();
    assert_eq!(
        InstallMarker::read_for_exe(&executable).unwrap(),
        Some(marker)
    );

    fs::write(
        marker_path(&directory),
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
