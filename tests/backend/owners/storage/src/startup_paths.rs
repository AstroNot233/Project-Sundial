use super::*;
use crate::{DataPath, RunMode, ScratchSpace, directory_id};

#[test]
fn installed_roots_keep_cache_logs_profiles_and_scratch_under_one_data_root() {
    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path()).unwrap();
    let layers = data.layers();
    assert_eq!(data.run_mode(), RunMode::Installed);
    assert_eq!(layers.global(), temp.path());
    assert!(
        directory_id::decode(layers.device_user().file_name().unwrap().to_str().unwrap()).is_some()
    );
    assert_eq!(layers.archive().parent(), Some(layers.device_user()));
    assert_eq!(layers.account(), None);
    assert_eq!(data.path(DataPath::Root), temp.path());
    assert_eq!(
        data.path(DataPath::Cache),
        temp.path().join(".axolotl/cache")
    );
    assert_eq!(
        data.path(DataPath::Logs),
        layers.device_user().join(".axolotl/logs")
    );
    assert_eq!(
        data.path(DataPath::Profiles),
        layers.archive().join(".axolotl/profiles")
    );
    assert_eq!(data.path(DataPath::Temp), temp.path().join(".axolotl/tmp"));
    assert_eq!(data.game().root(), temp.path().join(".axolotl/share"));

    for (space, parent) in [
        (ScratchSpace::Task, data.path(DataPath::Temp).to_owned()),
        (
            ScratchSpace::Worker,
            data.path(DataPath::Cache).join("workers"),
        ),
    ] {
        let scratch = data.scratch(space).unwrap();
        let path = scratch.path().to_owned();
        assert_eq!(path.parent(), Some(parent.as_path()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        }
        drop(scratch);
        assert!(!path.exists());
        assert!(parent.exists());
    }
}

#[test]
fn startup_prioritizes_portable_then_marker_then_registration_then_override() {
    let temp = tempfile::tempdir().unwrap();
    let current = temp.path().join("current");
    fs::create_dir(&current).unwrap();
    let install = temp.path().join("AXLauncher.app");
    #[cfg(target_os = "macos")]
    let executable = install.join("Contents/MacOS/axlauncher");
    #[cfg(not(target_os = "macos"))]
    let executable = install.join("axlauncher");
    let system = temp.path().join("system");
    let isolated = temp.path().join("override");
    let run = |registered: fn() -> bool| {
        select(
            scan_portable(current.clone()),
            Some(isolated.clone()),
            || Ok(system.clone()),
            || InstallMarker::read_for_exe(&executable).map(|marker| marker.is_some()),
            registered,
            |_| true,
        )
        .unwrap()
    };

    assert_eq!(run(|| false).path(DataPath::Root), isolated);
    assert_eq!(run(|| true).path(DataPath::Root), system);
    let marker = InstallMarker::new("stable".into(), "fixture".into(), 1).unwrap();
    crate::write_install_marker(&marker, &install).unwrap();
    assert_eq!(
        run(|| panic!("P1 takes precedence")).path(DataPath::Root),
        system
    );

    initialize_portable(&current).unwrap();
    let portable = run(|| panic!("Portable takes precedence"));
    assert_eq!(portable.run_mode(), RunMode::Portable);
    assert_eq!(portable.path(DataPath::Root), current);
    assert_eq!(portable.layers().global(), system);
    assert_eq!(
        portable.path(DataPath::Profiles),
        current.join(".axolotl/profiles")
    );
    assert_eq!(portable.game().root(), current.join(".axolotl/share"));
    let archive = Document::Archive.path(&current);
    fs::create_dir_all(archive.parent().unwrap()).unwrap();
    fs::write(&archive, br#"{"schema_version":1}"#).unwrap();
    assert_eq!(
        run(|| panic!("A published archive remains portable")).path(DataPath::Root),
        current
    );
    assert!(select_installed_data_dir(&current).is_err());
    assert!(!current.join(".axolotl/device-users").exists());
}

#[test]
fn startup_creates_and_reopens_portable_storage_without_adopting_partial_trees() {
    let temp = tempfile::tempdir().unwrap();
    let current = temp.path().join("current");
    fs::create_dir(&current).unwrap();
    let system = temp.path().join("system");
    let start = || {
        select(
            scan_portable(current.clone()),
            None,
            || Ok(system.clone()),
            || Ok(false),
            || false,
            |_| true,
        )
    };

    let private = current.join(AXOLOTL_DIRECTORY);
    fs::create_dir(&private).unwrap();
    assert_eq!(start().unwrap_err().kind(), io::ErrorKind::InvalidData);
    fs::remove_dir(&private).unwrap();

    let created = start().unwrap();
    assert_eq!(created.run_mode(), RunMode::Portable);
    assert_eq!(created.layers(), start().unwrap().layers());
    fs::write(private.join("native-instance.json"), b"{}").unwrap();
    assert_eq!(start().unwrap_err().kind(), io::ErrorKind::InvalidData);
}

#[test]
fn an_unavailable_working_directory_does_not_block_installed_evidence() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("system");
    for error in [io::ErrorKind::NotFound, io::ErrorKind::PermissionDenied] {
        let installed = select(
            Err(error.into()),
            None,
            || Ok(root.clone()),
            || Ok(true),
            || panic!("P1 takes precedence"),
            |_| panic!("no portable writes"),
        )
        .unwrap();
        assert_eq!(installed.path(DataPath::Root), root);
    }
}

#[test]
fn unreadable_portable_contents_do_not_block_registration_or_override() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("system");
    let override_root = temp.path().join("override");
    for registered in [true, false] {
        let installed = select(
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "cannot read .axolotl",
            )),
            Some(override_root.clone()),
            || Ok(root.clone()),
            || Ok(false),
            || registered,
            |_| panic!("no portable writes"),
        )
        .unwrap();
        assert_eq!(
            installed.path(DataPath::Root),
            if registered { &root } else { &override_root }
        );
    }
}

#[test]
fn managed_residue_keeps_a_portable_archive_reopenable() {
    let temp = tempfile::tempdir().unwrap();
    let current = temp.path().join("current");
    let private = current.join(".axolotl");
    fs::create_dir_all(private.join("profiles")).unwrap();
    fs::create_dir(private.join("share")).unwrap();
    for name in [
        ".removed-aaaaaaaaaaaaaaaaaaaaaaaaaa-00000000-0000-0000-0000-000000000000",
        "settings.json.invalid",
        "settings.json.invalid.0",
    ] {
        fs::write(private.join(name), "{}").unwrap();
    }
    let global = temp.path().join("system");

    let resolved = select(
        Ok((current.clone(), PortableStatus::Ready)),
        None,
        || Ok(global),
        || Ok(false),
        || false,
        |_| false,
    )
    .unwrap();

    assert_eq!(resolved.layers().archive(), current);
}

#[test]
fn an_unreadable_install_marker_does_not_block_the_cascade() {
    let temp = tempfile::tempdir().unwrap();
    let current = temp.path().join("current");
    fs::create_dir(&current).unwrap();
    let root = temp.path().join("system");
    let override_root = temp.path().join("override");
    for (registered, override_root, expected) in [
        (true, Some(override_root.clone()), RunMode::Installed),
        (false, Some(override_root), RunMode::Installed),
        (false, None, RunMode::Portable),
    ] {
        let data = select(
            scan_portable(current.clone()),
            override_root.clone(),
            || Ok(root.clone()),
            || Err(io::ErrorKind::PermissionDenied.into()),
            || registered,
            |_| true,
        )
        .unwrap();
        assert_eq!(data.run_mode(), expected);
        let expected = if registered {
            &root
        } else {
            override_root.as_ref().unwrap_or(&current)
        };
        assert_eq!(data.path(DataPath::Root), expected);
    }
}

#[test]
fn an_unmarked_custom_installation_does_not_initialize_an_unrelated_directory() {
    let temp = tempfile::tempdir().unwrap();
    let current = temp.path().join("current");
    let install = temp.path().join("custom-install");
    fs::create_dir(&current).unwrap();
    fs::create_dir(&install).unwrap();
    let executable = install.join("axlauncher");
    let root = temp.path().join("system");
    assert!(portable_launch_directory(&executable, &install));
    let data = select(
        scan_portable(current.clone()),
        None,
        || Ok(root.clone()),
        || Ok(false),
        || false,
        |path| portable_launch_directory(&executable, path),
    )
    .unwrap();
    assert_eq!(data.run_mode(), RunMode::Installed);
    assert_eq!(data.path(DataPath::Root), root);
    assert!(!current.join(AXOLOTL_DIRECTORY).exists());
}

#[test]
fn a_prepared_portable_archive_reopens_after_writing_its_managed_documents() {
    let temp = tempfile::tempdir().unwrap();
    let current = temp.path().join("current");
    let private = current.join(AXOLOTL_DIRECTORY);
    fs::create_dir_all(private.join("profiles")).unwrap();
    fs::create_dir_all(private.join("share")).unwrap();
    let archive = Document::Archive.path(&current);
    fs::write(&archive, br#"{"schema_version":1}"#).unwrap();
    {
        let _lock = Document::Archive.lock(&current).unwrap();
        assert!(matches!(
            portable_status(&current).unwrap(),
            PortableStatus::Ready
        ));
    }
    let global = temp.path().join("global");
    fs::create_dir(&global).unwrap();
    let first = select(
        Ok((current.clone(), PortableStatus::Ready)),
        None,
        || Ok(global.clone()),
        || Ok(false),
        || false,
        |_| false,
    )
    .unwrap();
    let second = select(
        Ok((current.clone(), portable_status(&current).unwrap())),
        None,
        || Ok(global),
        || Ok(false),
        || false,
        |_| false,
    )
    .unwrap();

    assert_eq!(first.run_mode(), RunMode::Portable);
    assert_eq!(first.layers().archive(), current);
    assert_eq!(second.layers().archive(), current);
}

#[cfg(target_os = "linux")]
#[test]
fn linux_recognizes_a_user_local_installation() {
    let home = tempfile::tempdir().unwrap();
    let installed = home.path().join(".local/bin/axlauncher");
    fs::create_dir_all(installed.parent().unwrap()).unwrap();
    fs::write(&installed, b"fixture").unwrap();
    assert!(linux_installation(&installed, Some(home.path())));
}
