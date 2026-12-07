use super::*;

#[test]
fn platform_defaults_keep_data_cache_and_temporary_roots_separate() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let cache = root.path().join("cache");
    let temp = root.path().join("temp");
    let paths = crate::startup::installed_roots(&data, &cache, &temp)
        .map(|roots| {
            DataDir::from_resolved_roots(
                RunMode::Installed,
                roots.config,
                roots.workspace,
                roots.cache,
                roots.temp,
            )
            .unwrap()
        })
        .unwrap();
    assert_eq!(paths.mode(), RunMode::Installed);

    assert_eq!(paths.identity(), data.join("AXLauncher"));
    assert_eq!(paths.path(DataPath::Logs), data.join("AXLauncher/logs"));
    assert_eq!(
        paths.path(DataPath::Workspace),
        data.join("AXLauncher/.axolotl")
    );
    assert_eq!(
        paths.path(DataPath::Profiles),
        data.join("AXLauncher/.axolotl/profiles")
    );
    assert_eq!(paths.path(DataPath::Cache), cache.join("AXLauncher"));
    assert_eq!(
        paths.path(DataPath::AuthAgent),
        cache.join("AXLauncher/authlib-injector/authlib-injector-1.2.8.jar")
    );
    assert_eq!(paths.path(DataPath::Temp), temp);
    assert_eq!(
        paths.document(Document::Settings),
        data.join("AXLauncher/settings/settings.json")
    );
    assert_eq!(
        paths.document(Document::ContentNamesIndex),
        cache.join("AXLauncher/content-names.sqlite3")
    );
}

#[test]
fn an_isolated_root_contains_every_scope() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path();
    let paths = DataDir::isolated(path).unwrap();
    assert_eq!(paths.mode(), RunMode::Isolated);

    assert_eq!(paths.identity(), path);
    assert_eq!(paths.path(DataPath::Cache), path.join("cache"));
    assert_eq!(paths.path(DataPath::Logs), path.join("logs"));
    assert_eq!(
        paths.path(DataPath::Profiles),
        path.join(".axolotl/profiles")
    );
    assert_eq!(paths.path(DataPath::Temp), path.join("tmp"));
}

#[test]
fn session_overrides_do_not_change_snapshots_already_held_by_workers() {
    let root = tempfile::tempdir().unwrap();
    let mut paths = DataDir::isolated(root.path()).unwrap();
    let worker_paths = paths.clone();
    let other = root.path().join("other");
    paths
        .set_directory(Directory::Workspace, Some(&other))
        .unwrap();
    assert_eq!(paths.identity(), root.path());
    assert_eq!(paths.path(DataPath::Profiles), other.join("profiles"));
    assert_eq!(paths.path(DataPath::Cache), root.path().join("cache"));
    assert_eq!(paths.path(DataPath::Temp), root.path().join("tmp"));
    assert_eq!(paths.game().root(), other.join("meta"));
    let hash = "a9993e364706816aba3e25717850c26c9cd0d89d";
    assert_eq!(
        paths
            .game()
            .native_classifier_archive(Path::new("native.jar"), Some(hash)),
        other
            .join("meta/minecraft-natives")
            .join(format!("{hash}.jar"))
    );
    assert!(!other.exists());
    assert_eq!(
        worker_paths.path(DataPath::Cache),
        root.path().join("cache")
    );

    paths.set_directory(Directory::Workspace, None).unwrap();
    for location in [
        DataPath::Config,
        DataPath::Cache,
        DataPath::Logs,
        DataPath::Workspace,
        DataPath::Profiles,
        DataPath::Temp,
        DataPath::JavaVersions,
        DataPath::DownloadProbe,
        DataPath::AuthAgent,
    ] {
        assert_eq!(paths.path(location), worker_paths.path(location));
    }
}

#[test]
fn invalid_override_does_not_replace_the_current_directory() {
    let root = tempfile::tempdir().unwrap();
    let file = tempfile::NamedTempFile::new_in(root.path()).unwrap();
    let mut paths = DataDir::isolated(root.path()).unwrap();
    let error = paths
        .set_directory(Directory::Workspace, Some(file.path()))
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotADirectory);
    assert!(
        paths
            .set_directory(Directory::Workspace, Some(Path::new("")))
            .is_err()
    );
    assert_eq!(paths.identity(), root.path());
}

#[test]
fn task_scratch_cleans_up_only_its_own_directory() {
    let root = tempfile::tempdir().unwrap();
    let paths = DataDir::isolated(root.path()).unwrap();
    let scratch_root = paths.path(DataPath::Temp);
    let scratch = paths.scratch(ScratchSpace::Task).unwrap();
    let path = scratch.path().to_path_buf();
    assert_eq!(path.parent(), Some(scratch_root));
    assert!(path.is_dir());
    drop(scratch);
    assert!(!path.exists());
    assert!(scratch_root.is_dir());
}

#[test]
fn worker_scratch_uses_the_cache_scope() {
    let root = tempfile::tempdir().unwrap();
    let paths = DataDir::isolated(root.path()).unwrap();
    let cache = paths.path(DataPath::Cache);
    let temp = paths.path(DataPath::Temp);

    let scratch = paths.scratch(ScratchSpace::Worker).unwrap();
    let path = scratch.path().to_path_buf();
    assert_eq!(path.parent(), Some(cache.join("workers").as_path()));
    assert!(!temp.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    }
    drop(scratch);
    assert!(!path.exists());
}

#[test]
fn installed_cache_has_a_subdirectory_when_platform_roots_coincide() {
    let root = tempfile::tempdir().unwrap();
    let paths =
        crate::startup::installed_roots(root.path(), root.path(), &root.path().join("temp"))
            .unwrap();
    assert_eq!(paths.cache, root.path().join("AXLauncher/cache"));
}

#[test]
fn portable_worker_snapshot_keeps_machine_and_scratch_roots_on_the_host() {
    let root = tempfile::tempdir().unwrap();
    let portable = root.path().join("portable/.axolotl");
    let cache = root.path().join("host/cache");
    let temp = root.path().join("host/temp");
    let paths = DataDir::from_resolved_roots(
        RunMode::Portable,
        portable.clone(),
        portable.clone(),
        cache.clone(),
        temp.clone(),
    )
    .unwrap();
    assert_eq!(paths.mode(), RunMode::Portable);
    assert_eq!(paths.identity(), portable);
    assert_eq!(paths.path(DataPath::Workspace), portable);
    assert_eq!(paths.path(DataPath::Cache), cache);
    assert_eq!(paths.path(DataPath::Temp), temp);
}

#[test]
fn portable_paths_relocate_only_when_the_replacement_exists() {
    let root = tempfile::tempdir().unwrap();
    let previous = root.path().join("old launcher");
    let current = root.path().join("new launcher");
    let data_path = current.join(".axolotl");
    let moved = data_path.join("profiles").join("Example");
    std::fs::create_dir_all(&moved).unwrap();
    let data = DataDir::from_resolved_roots(
        RunMode::Portable,
        data_path.clone(),
        data_path,
        root.path().join("cache"),
        root.path().join("temp"),
    )
    .unwrap();
    let saved = previous.join(".axolotl/profiles/Example");
    assert_eq!(data.relocate_portable(&saved, &previous), Some(moved));
    assert_eq!(
        data.relocate_portable(&root.path().join("unrelated"), &previous),
        None
    );
    assert_eq!(data.relocate_portable(data.identity(), &previous), None);
}

#[cfg(windows)]
#[test]
fn portable_paths_use_the_previous_drive_only_for_paths_outside_the_launcher() {
    let previous = Path::new(r"D:\old launcher");
    let current = Path::new(r"E:\new launcher");
    let relocate = |path| crate::portable::relocate(Path::new(path), previous, current);
    assert_eq!(
        relocate(r"D:\games\minecraft"),
        Some(PathBuf::from(r"E:\games\minecraft"))
    );
    assert_eq!(
        relocate(r"D:\old launcher\games\minecraft"),
        Some(PathBuf::from(r"E:\new launcher\games\minecraft"))
    );
    assert_eq!(relocate(r"C:\games\minecraft"), None);
}
