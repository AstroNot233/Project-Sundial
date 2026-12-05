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
    let run = |registered: fn(&Path) -> bool| {
        select(
            &current,
            &executable,
            Some(isolated.clone()),
            || Ok(system.clone()),
            registered,
        )
        .unwrap()
    };

    assert_eq!(run(|_| false).path(DataPath::Root), isolated);
    assert_eq!(run(|_| true).path(DataPath::Root), system);
    let marker = InstallMarker::new("stable".into(), "fixture".into(), 1).unwrap();
    marker.write_to_install_dir(&install).unwrap();
    assert_eq!(
        run(|_| panic!("P1 takes precedence")).path(DataPath::Root),
        system
    );

    initialize_portable(&current).unwrap();
    let portable = run(|_| panic!("Portable takes precedence"));
    assert_eq!(portable.run_mode(), RunMode::Portable);
    assert_eq!(portable.path(DataPath::Root), current);
    assert_eq!(portable.layers().global(), system);
    assert_eq!(
        portable.path(DataPath::Profiles),
        current.join(".axolotl/profiles")
    );
    assert_eq!(portable.game().root(), current.join(".axolotl/share"));
}

#[test]
fn startup_creates_and_reopens_portable_storage_without_adopting_partial_trees() {
    let temp = tempfile::tempdir().unwrap();
    let current = temp.path().join("current");
    fs::create_dir(&current).unwrap();
    let executable = temp.path().join("remote/axlauncher");
    let system = temp.path().join("system");
    let start = || {
        select(
            &current,
            &executable,
            None,
            || Ok(system.clone()),
            |_| false,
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
