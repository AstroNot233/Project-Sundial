// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The port for resolving mod loader versions and installation profiles.
//!
//! Fabric, Legacy Fabric and Quilt publish profiles directly. Forge and
//! NeoForge resolve to an installer archive. Installation downloads and verifies
//! that file, then passes its bytes back to the provider to read the profile.
//! Providers need no filesystem, Java or launcher state.

use std::fmt;
use std::future::Future;

use axlauncher_network_spi::FetchError;

/// Which mod loader a provider implements.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Deserialize, serde::Serialize,
)]
pub enum LoaderKind {
    Fabric,
    LegacyFabric,
    Quilt,
    Forge,
    NeoForge,
    OptiFine,
}

impl LoaderKind {
    /// Every kind this build knows how to name, in the order a picker shows
    /// them.
    pub const ALL: [Self; 6] = [
        Self::Fabric,
        Self::LegacyFabric,
        Self::Quilt,
        Self::Forge,
        Self::NeoForge,
        Self::OptiFine,
    ];

    /// The spelling this build stores in an instance and shows to a user.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fabric => "fabric",
            Self::LegacyFabric => "legacy-fabric",
            Self::Quilt => "quilt",
            Self::Forge => "forge",
            Self::NeoForge => "neoforge",
            Self::OptiFine => "optifine",
        }
    }

    /// The kind `value` names, ignoring case and surrounding space.
    ///
    /// A loader chosen elsewhere — a hand-edited manifest, an import — is read
    /// through this, so an unknown name is `None` rather than a wildcard.
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }
}

impl fmt::Display for LoaderKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// One loader version a provider offers for a game version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderVersion {
    /// The loader's own version, as its metadata names it.
    pub version: String,
    /// Whether the provider marks it stable; `None` when it does not say.
    /// A provider's API is not obliged to have the concept.
    pub stable: Option<bool>,
}

/// What to install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderRequest {
    /// The vanilla version to attach the loader to.
    pub game_version: String,
    /// The loader version to install; `None` asks the provider to choose its
    /// recommended one.
    pub loader_version: Option<String>,
}

/// A loader resolved into what an install needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderProfile {
    /// The managed version id, which becomes a folder under `versions/`.
    pub version_id: String,
    /// The provider's version document, including any inheritance it declares.
    pub document: Vec<u8>,
    /// Installer-only JSON with embedded file references resolved to coordinates.
    pub installer_recipe: Option<Vec<u8>>,
    /// Files the profile refers to that no repository serves, at paths relative
    /// to the game root.
    ///
    /// Most loaders publish their libraries to a Maven repository and this is
    /// empty. A loader whose installer ships artifacts inside itself needs them
    /// on disk before its processors can find them; returning them here keeps
    /// the provider free of filesystem access and the write in one place.
    pub files: Vec<LoaderFile>,
}

/// The profile or installer selected for a loader installation.
#[axlauncher_attributes::compat_scope]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoaderResolution {
    Profile(LoaderProfile),
    Installer {
        primary: LoaderInstaller,
        #[compat(
            reason = "Carry fallback Forge Maven installer coordinate with trailing Minecraft version suffix",
            remove_when = "Historical 4-component Forge builds with trailing game suffixes are dropped"
        )]
        alternate: Option<LoaderInstaller>,
    },
}

/// An installer archive to download before its profile can be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderInstaller {
    /// The official installer URL.
    pub url: String,
    /// The SHA-1 published beside the archive, when available.
    pub sha1: Option<String>,
    /// The path under the libraries directory, with `/` separators.
    pub path: String,
}

/// One file a loader's installer places.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderFile {
    /// The path under the game root, with `/` separators.
    pub path: String,
    pub bytes: Vec<u8>,
}

/// Why a loader could not be listed or resolved.
#[derive(Debug)]
pub enum LoaderError {
    /// The launcher has no provider for this loader, or the provider does not read installers.
    Unsupported { loader: LoaderKind },
    /// The metadata service could not be reached, or refused the request.
    Unavailable {
        loader: LoaderKind,
        source: FetchError,
    },
    /// The service answered with something that is not a loader listing or
    /// profile.
    Malformed { loader: LoaderKind, reason: String },
    /// The loader publishes no version for this game version.
    NoVersions {
        loader: LoaderKind,
        game_version: String,
    },
    /// The requested loader version is not one the provider offers.
    UnknownVersion { loader: LoaderKind, version: String },
}

impl fmt::Display for LoaderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported { loader } => {
                write!(formatter, "this build has no provider for {loader}")
            }
            Self::Unavailable { loader, source } => {
                write!(formatter, "cannot reach {loader}'s metadata: {source}")
            }
            Self::Malformed { loader, reason } => {
                write!(formatter, "{loader} answered with {reason}")
            }
            Self::NoVersions {
                loader,
                game_version,
            } => write!(
                formatter,
                "{loader} has no version for Minecraft {game_version}"
            ),
            Self::UnknownVersion { loader, version } => {
                write!(formatter, "{loader} {version} is not offered")
            }
        }
    }
}

impl std::error::Error for LoaderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unavailable { source, .. } => Some(source),
            Self::Unsupported { .. }
            | Self::Malformed { .. }
            | Self::NoVersions { .. }
            | Self::UnknownVersion { .. } => None,
        }
    }
}

/// Loader versions and profiles from a loader's metadata service.
///
/// A picker can list versions before resolving one. A pinned resolution
/// can use a profile endpoint or installer checksum directly.
pub trait ModLoader {
    /// Which loader this provider installs.
    fn kind(&self) -> LoaderKind;

    /// The loader versions offered for `game_version`, newest first.
    ///
    /// No version for that game version is [`LoaderError::NoVersions`], not an
    /// empty list: "this loader does not support 1.5.2" and "the request
    /// succeeded and there is nothing to show" lead a caller to different
    /// messages.
    fn versions(
        &self,
        game_version: &str,
    ) -> impl Future<Output = Result<Vec<LoaderVersion>, LoaderError>>;

    /// Resolves a loader into a profile or the installer that contains it.
    fn resolve(
        &self,
        request: LoaderRequest,
    ) -> impl Future<Output = Result<LoaderResolution, LoaderError>>;

    /// Reads an installer this provider resolved into the profile an install writes.
    fn installer_profile(
        &self,
        installer: &[u8],
        game_version: &str,
    ) -> Result<LoaderProfile, LoaderError>;
}

#[cfg(test)]
#[path = "../../../../tests/backend/contracts/spi/src/loader.rs"]
mod tests;
