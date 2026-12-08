//! Game tree paths and locks shared by install and launch.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use crate::ManagedFile;
use crate::file_lock::{self, LockError, Mode};
use crate::minecraft::{self, NATIVE_ARCHIVE_CACHE};

const SHA1_HEX_LENGTH: usize = 40;

/// The access to protect with a launcher-managed game lock.
#[derive(Clone, Copy)]
pub enum GameAccess<'id> {
    Install,
    Launch,
    PlayVersion(&'id str),
    PlayContent(&'id Path),
    EditVersion(&'id str),
    EditContent(&'id Path),
    WriteInstanceSettings(&'id Path),
    ExtractNatives(&'id str),
}

/// A game version's document, jar, extracted natives or logging configuration.
#[derive(Clone, Copy)]
pub enum VersionPath {
    Document,
    ClientJar,
    LocalNatives,
    LogConfig,
    ProcessorIncomplete,
}

/// Positions named by an asset index.
#[axlauncher_attributes::compat_scope]
#[derive(Clone, Copy)]
pub enum AssetPath<'id> {
    Index(&'id str),
    #[compat(
        reason = "Minecraft 1.6 to 1.7.2 asset indexes materialize a flat tree under assets/virtual",
        remove_when = "Minecraft versions prior to 1.7.3 are dropped"
    )]
    Virtual(&'id str),
    #[compat(
        reason = "Pre-1.6 asset indexes materialize a flat tree under resources/",
        remove_when = "Minecraft versions prior to 1.6 are dropped"
    )]
    Resources(&'id Path),
}

/// An installed game tree, with a native archive cache only for shared installs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameDir {
    root: PathBuf,
    versions: PathBuf,
    libraries: PathBuf,
    assets: PathBuf,
    layout: GameLayout,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameLayout {
    Axolotl,
    AxolotlShared { archive_cache: PathBuf },
    Minecraft { launcher_cache: PathBuf },
}

impl GameDir {
    pub(super) fn shared(root: PathBuf, native_cache: PathBuf) -> Self {
        Self::new(
            root,
            GameLayout::AxolotlShared {
                archive_cache: native_cache,
            },
        )
    }

    /// A caller-supplied game root with an explicit filesystem layout.
    pub fn new(root: impl Into<PathBuf>, layout: GameLayout) -> Self {
        let root = root.into();
        Self {
            versions: root.join("versions"),
            libraries: root.join("libraries"),
            assets: root.join("assets"),
            root,
            layout,
        }
    }

    fn is_minecraft(&self) -> bool {
        matches!(self.layout, GameLayout::Minecraft { .. })
    }

    pub fn layout(&self) -> &GameLayout {
        &self.layout
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn versions(&self) -> &Path {
        &self.versions
    }

    fn version_folder(&self, id: &str) -> PathBuf {
        self.versions().join(id)
    }

    pub fn version_path(&self, id: &str, path: VersionPath) -> PathBuf {
        match path {
            VersionPath::Document => self.version_folder(id).join(format!("{id}.json")),
            VersionPath::ClientJar => self.version_folder(id).join(format!("{id}.jar")),
            VersionPath::LocalNatives if self.is_minecraft() => {
                self.version_folder(id).join(format!("{id}-natives"))
            }
            VersionPath::LocalNatives => self.root.join("natives").join(id),
            VersionPath::LogConfig if self.is_minecraft() => {
                self.assets.join("log_configs").join(id)
            }
            VersionPath::LogConfig => self.root.join("log_configs").join(id),
            VersionPath::ProcessorIncomplete if self.is_minecraft() => {
                ManagedFile::MinecraftProcessorIncomplete.path(&self.version_folder(id))
            }
            VersionPath::ProcessorIncomplete => {
                self.version_folder(id).join(".processors-incomplete")
            }
        }
    }

    pub fn libraries(&self) -> &Path {
        &self.libraries
    }

    pub fn assets(&self) -> &Path {
        &self.assets
    }

    pub fn asset_object(&self, hash: &str) -> Option<PathBuf> {
        let prefix = hash.get(..2)?;
        if !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        Some(self.assets().join("objects").join(prefix).join(hash))
    }

    #[axlauncher_attributes::compat_scope]
    pub fn asset_path(&self, path: AssetPath<'_>) -> PathBuf {
        match path {
            AssetPath::Index(id) => self.assets.join("indexes").join(format!("{id}.json")),
            #[compat(
                reason = "Minecraft 1.6 to 1.7.2 asset indexes resolve flat paths under assets/virtual",
                remove_when = "Minecraft versions prior to 1.7.3 are dropped"
            )]
            AssetPath::Virtual(id) => self.assets.join("virtual").join(id),
            #[compat(
                reason = "Pre-1.6 asset indexes in .minecraft resolve flat paths under game_directory/resources",
                remove_when = "Minecraft versions prior to 1.6 are dropped"
            )]
            AssetPath::Resources(game_directory) if self.is_minecraft() => {
                game_directory.join("resources")
            }
            #[compat(
                reason = "Pre-1.6 asset indexes in managed layouts resolve flat paths under root/resources",
                remove_when = "Minecraft versions prior to 1.6 are dropped"
            )]
            AssetPath::Resources(_) => self.root.join("resources"),
        }
    }

    /// Install and launch try the whole tree; extraction waits for its version.
    pub fn lock(&self, access: GameAccess<'_>) -> Result<File, LockError> {
        let (path, mode) = match access {
            GameAccess::PlayContent(directory) => {
                return file_lock::lock_content_game(self.root(), directory, Mode::TryShared);
            }
            GameAccess::EditContent(directory) => {
                return file_lock::lock_content_game(self.root(), directory, Mode::TryExclusive);
            }
            GameAccess::WriteInstanceSettings(directory) => {
                return file_lock::lock_minecraft_settings(self.root(), directory);
            }
            GameAccess::Install => (self.install_lock_path(), Mode::TryExclusive),
            GameAccess::Launch => (self.install_lock_path(), Mode::TryShared),
            GameAccess::PlayVersion(id) => (self.version_lock_path(id, "play"), Mode::TryShared),
            GameAccess::EditVersion(id) => (self.version_lock_path(id, "play"), Mode::TryExclusive),
            GameAccess::ExtractNatives(id) => (self.native_lock_path(id), Mode::WaitExclusive),
        };
        file_lock::with_parents(&path, mode)
    }

    fn install_lock_path(&self) -> PathBuf {
        if self.is_minecraft() {
            ManagedFile::MinecraftInstallLock.path(self.root())
        } else {
            self.root.join(".install.lock")
        }
    }

    fn native_lock_path(&self, id: &str) -> PathBuf {
        if self.is_minecraft() {
            self.version_lock_path(id, "natives")
        } else {
            self.root
                .join("natives")
                .join(".locks")
                .join(format!("{id}.lock"))
        }
    }

    fn version_lock_path(&self, id: &str, purpose: &str) -> PathBuf {
        let folder = self.version_folder(id);
        let canonical = folder.canonicalize().unwrap_or(folder);
        let digest = minecraft::path_digest(&canonical);
        minecraft::locks(self.root()).join(format!("{purpose}-{digest}.lock"))
    }

    pub fn natives(&self, id: &str) -> io::Result<PathBuf> {
        match &self.layout {
            GameLayout::Axolotl | GameLayout::AxolotlShared { .. } => {
                Ok(self.root.join("natives").join(id))
            }
            GameLayout::Minecraft { launcher_cache } => minecraft::native_directory(
                &self.version_folder(id),
                self.version_path(id, VersionPath::LocalNatives),
                &launcher_cache.join(NATIVE_ARCHIVE_CACHE),
            ),
        }
    }

    /// The single location of an archive from a manifest's native-classifier map.
    ///
    /// A shared tree caches it by SHA-1 when the hash is usable. Other trees
    /// and classifiers without a usable hash use the manifest's Maven layout.
    pub fn native_classifier_archive(&self, maven_relative: &Path, sha1: Option<&str>) -> PathBuf {
        if let (
            GameLayout::AxolotlShared {
                archive_cache: cache,
            },
            Some(sha1),
        ) = (&self.layout, sha1)
            && is_sha1(sha1)
        {
            return cache.join(format!("{sha1}.jar"));
        }
        self.libraries().join(maven_relative)
    }
}

fn is_sha1(value: &str) -> bool {
    value.len() == SHA1_HEX_LENGTH && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/storage/layout/src/game_dir.rs"]
mod tests;
