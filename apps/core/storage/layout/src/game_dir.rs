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
    ExtractNatives(&'id str),
}

/// A game version's document, jar, extracted natives or logging configuration.
#[derive(Clone, Copy)]
pub enum VersionPath {
    Document,
    ClientJar,
    LogConfig,
    ProcessorIncomplete,
}

/// Positions named by an asset index.
#[derive(Clone, Copy)]
pub enum AssetPath<'id> {
    Index(&'id str),
    Virtual(&'id str),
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
    Axolotl { archive_cache: Option<PathBuf> },
    Minecraft { natives_fallback: PathBuf },
}

impl GameDir {
    pub(super) fn shared(root: PathBuf, native_cache: PathBuf) -> Self {
        Self::new(
            root,
            GameLayout::Axolotl {
                archive_cache: Some(native_cache),
            },
        )
    }

    fn new(root: PathBuf, layout: GameLayout) -> Self {
        Self {
            versions: root.join("versions"),
            libraries: root.join("libraries"),
            assets: root.join("assets"),
            root,
            layout,
        }
    }

    /// A caller-supplied game tree that must not use the shared archive cache.
    pub fn standalone(root: impl Into<PathBuf>) -> Self {
        Self::new(
            root.into(),
            GameLayout::Axolotl {
                archive_cache: None,
            },
        )
    }

    /// A native Minecraft tree with disposable extraction fallback in the launcher cache.
    pub fn minecraft(root: impl Into<PathBuf>, launcher_cache: &Path) -> Self {
        Self::new(
            root.into(),
            GameLayout::Minecraft {
                natives_fallback: launcher_cache.join(NATIVE_ARCHIVE_CACHE),
            },
        )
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

    pub fn version_path(&self, id: &str, path: VersionPath) -> PathBuf {
        match path {
            VersionPath::Document => self.versions.join(id).join(format!("{id}.json")),
            VersionPath::ClientJar => self.versions.join(id).join(format!("{id}.jar")),
            VersionPath::LogConfig if self.is_minecraft() => {
                self.assets.join("log_configs").join(id)
            }
            VersionPath::LogConfig => self.root.join("log_configs").join(id),
            VersionPath::ProcessorIncomplete if self.is_minecraft() => {
                ManagedFile::MinecraftProcessorIncomplete.path(&self.versions.join(id))
            }
            VersionPath::ProcessorIncomplete => {
                self.versions.join(id).join(".processors-incomplete")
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

    pub fn asset_path(&self, path: AssetPath<'_>) -> PathBuf {
        match path {
            AssetPath::Index(id) => self.assets.join("indexes").join(format!("{id}.json")),
            AssetPath::Virtual(id) => self.assets.join("virtual").join(id),
            AssetPath::Resources(game_directory) => {
                let directory = if self.is_minecraft() {
                    game_directory
                } else {
                    self.root()
                };
                directory.join("resources")
            }
        }
    }

    /// Install and launch try the whole tree; extraction waits for its version.
    pub fn lock(&self, access: GameAccess<'_>) -> Result<File, LockError> {
        let path = self.lock_path(access);
        let mode = match access {
            GameAccess::Install => Mode::TryExclusive,
            GameAccess::Launch => Mode::TryShared,
            GameAccess::ExtractNatives(_) => Mode::WaitExclusive,
        };
        file_lock::with_parents(&path, mode)
    }

    fn lock_path(&self, access: GameAccess<'_>) -> PathBuf {
        match access {
            GameAccess::Install | GameAccess::Launch if self.is_minecraft() => {
                ManagedFile::MinecraftInstallLock.path(self.root())
            }
            GameAccess::Install | GameAccess::Launch => self.root.join(".install.lock"),
            GameAccess::ExtractNatives(id) if self.is_minecraft() => {
                let digest = minecraft::path_digest(&self.versions.join(id));
                ManagedFile::MinecraftLocks
                    .path(self.root())
                    .join(format!("natives-{digest}.lock"))
            }
            GameAccess::ExtractNatives(id) => self
                .root
                .join("natives")
                .join(".locks")
                .join(format!("{id}.lock")),
        }
    }
    pub fn natives(&self, id: &str) -> io::Result<PathBuf> {
        match &self.layout {
            GameLayout::Axolotl { .. } => Ok(self.root.join("natives").join(id)),
            GameLayout::Minecraft { natives_fallback } => {
                minecraft::native_directory(&self.versions.join(id), id, natives_fallback)
            }
        }
    }

    /// The single location of an archive from a manifest's native-classifier map.
    ///
    /// A shared tree caches it by SHA-1 when the hash is usable. Other trees
    /// and classifiers without a usable hash use the manifest's Maven layout.
    pub fn native_classifier_archive(&self, maven_relative: &Path, sha1: Option<&str>) -> PathBuf {
        if let (
            GameLayout::Axolotl {
                archive_cache: Some(cache),
            },
            Some(sha1),
        ) = (&self.layout, sha1)
            && sha1.len() == SHA1_HEX_LENGTH
            && sha1.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return cache.join(format!("{sha1}.jar"));
        }
        self.libraries().join(maven_relative)
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/storage/layout/src/game_dir.rs"]
mod tests;
