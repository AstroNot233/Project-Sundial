use super::*;
use crate::{ContentWriterLock, ManagedFile};

#[test]
fn a_minecraft_tree_uses_the_games_locations() {
    let root = Path::new("minecraft");
    let game = GameDir::new(
        root,
        GameLayout::Minecraft {
            launcher_cache: (Path::new("launcher-cache")).to_path_buf(),
        },
    );
    let folder = root.join("versions/custom");
    let maven = Path::new("org/example/native/1/native-1.jar");
    assert_eq!(game.versions(), root.join("versions"));
    assert_eq!(game.libraries(), root.join("libraries"));
    assert_eq!(game.assets(), root.join("assets"));
    assert_eq!(
        game.asset_path(AssetPath::Index("id")),
        root.join("assets/indexes/id.json")
    );
    assert_eq!(
        game.asset_path(AssetPath::Virtual("id")),
        root.join("assets/virtual/id")
    );
    assert_eq!(
        game.asset_object("1234").unwrap(),
        root.join("assets/objects/12/1234")
    );
    assert_eq!(
        game.version_path("custom", VersionPath::Document),
        folder.join("custom.json")
    );
    assert_eq!(
        game.version_path("custom", VersionPath::ClientJar),
        folder.join("custom.jar")
    );
    assert_eq!(
        game.version_path("custom", VersionPath::ProcessorIncomplete),
        folder.join("AXLauncher/processors-incomplete")
    );
    assert_eq!(
        game.version_path("client.xml", VersionPath::LogConfig),
        root.join("assets/log_configs/client.xml")
    );
    assert_eq!(
        game.natives("custom").unwrap(),
        folder.join("custom-natives")
    );
    assert_eq!(
        game.asset_path(AssetPath::Resources(&folder)),
        folder.join("resources")
    );
    assert_eq!(
        game.asset_path(AssetPath::Resources(root)),
        root.join("resources")
    );
    assert_eq!(
        game.native_classifier_archive(maven, Some("a9993e364706816aba3e25717850c26c9cd0d89d")),
        root.join("libraries").join(maven)
    );
}

#[test]
fn minecraft_private_files_follow_their_owning_directory() {
    let root = Path::new("minecraft");
    let folder = root.join("versions/custom");
    assert_eq!(
        ManagedFile::MinecraftInstanceSettings.path(&folder),
        folder.join("AXLauncher/instance.json")
    );
    assert_eq!(
        ManagedFile::MinecraftStaging.path(root),
        root.join("AXLauncher/staging")
    );
    assert_eq!(
        ManagedFile::MinecraftContentCache.path(&folder),
        folder.join("AXLauncher/content-cache")
    );
    assert_eq!(
        ManagedFile::MinecraftContentStaging.path(root),
        root.join("AXLauncher/content-staging")
    );
}

#[test]
fn unicode_natives_fall_back_to_a_distinct_ascii_directory_per_version_path() {
    let cache = Path::new("launcher-cache");
    let game = GameDir::new(
        "minecraft",
        GameLayout::Minecraft {
            launcher_cache: (cache).to_path_buf(),
        },
    );
    let first = game.natives("雪").unwrap();
    let second = GameDir::new(
        "other",
        GameLayout::Minecraft {
            launcher_cache: (cache).to_path_buf(),
        },
    )
    .natives("雪")
    .unwrap();
    assert_eq!(first.parent().unwrap(), cache.join("minecraft-natives"));
    let digest = first.file_name().unwrap().to_str().unwrap();
    assert_eq!(digest.len(), 64);
    assert!(digest.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(first, game.natives("雪").unwrap());
    assert_ne!(first, second);
}

#[test]
fn unusable_minecraft_fallback_names_the_launcher_cache() {
    let cache = Path::new("雪");
    let game = GameDir::new(
        "minecraft",
        GameLayout::Minecraft {
            launcher_cache: (cache).to_path_buf(),
        },
    );
    assert!(game.natives("ascii").is_ok());
    assert!(game.natives("雪").unwrap_err().to_string().contains("雪"));
}

#[test]
fn minecraft_locks_live_outside_version_folders() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let game = GameDir::new(
        root,
        GameLayout::Minecraft {
            launcher_cache: (root).to_path_buf(),
        },
    );
    let version = game.version_path("fixture", VersionPath::Document);
    let directory = version.parent().unwrap();
    std::fs::create_dir_all(directory).unwrap();
    let launch = game.lock(GameAccess::Launch).unwrap();
    assert!(game.lock(GameAccess::Install).is_err());
    let natives = game.lock(GameAccess::ExtractNatives("fixture")).unwrap();
    let content = ContentWriterLock::for_minecraft(root, directory).unwrap();
    assert!(root.join("AXLauncher/install.lock").is_file());
    assert_eq!(
        std::fs::read_dir(root.join("AXLauncher/locks"))
            .unwrap()
            .count(),
        2
    );
    assert_eq!(std::fs::read_dir(directory).unwrap().count(), 0);
    drop((launch, natives, content));
}
