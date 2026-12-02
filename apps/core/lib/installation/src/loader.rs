// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Writing a resolved loader profile into the game root.
//!
//! Installation acquires the vanilla version and resolves the loader in
//! parallel. If the provider names an installer archive, installation downloads
//! it through the file downloader and hands its bytes to the provider.
//! Installation validates the resolved profile and files before placement.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use axlauncher_install::prepare::{Prepared, Progress};
use axlauncher_launch::{ChainError, Version, resolve};
use axlauncher_spi::{LoaderProfile, LoaderResolution};
use axlauncher_storage::{GameDir, VersionPath, processor_marker::ProcessorMarker, write_atomic};
use axlauncher_worker::Cancellation;

mod document;
mod installer;

pub use document::axolotl_document;

/// Longest version id accepted; long enough for any loader's own scheme.
const MAX_ID_LEN: usize = 120;

/// What a placed profile left on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    /// The id the profile was written under.
    pub version_id: String,
    /// The version document's path.
    pub document: PathBuf,
    /// How many extra files the loader brought with it.
    pub files: usize,
}

/// Why a profile was not placed.
#[derive(Debug)]
pub enum PlaceError {
    /// The profile's version id cannot be a directory name.
    InvalidId { id: String },
    /// One of the profile's file paths could leave the game root.
    InvalidPath { path: String },
    /// The provider's version document could not be decoded or encoded.
    Document {
        id: String,
        source: serde_json::Error,
    },
    /// The profile's inherited game version could not be resolved.
    Inheritance { source: ChainError },
    /// A write failed.
    Write { path: PathBuf, source: io::Error },
}

impl fmt::Display for PlaceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId { id } => write!(
                formatter,
                "\"{id}\" is not a usable version id: use 1-{MAX_ID_LEN} characters from a-z, A-Z, 0-9, '-', '_', '.' and '+'"
            ),
            Self::InvalidPath { path } => {
                write!(formatter, "\"{path}\" is not a path inside the game root")
            }
            Self::Document { id, source } => {
                write!(formatter, "cannot process profile {id}: {source}")
            }
            Self::Inheritance { source } => {
                write!(formatter, "cannot resolve the loader profile: {source}")
            }
            Self::Write { path, source } => {
                write!(formatter, "cannot write {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for PlaceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Write { source, .. } => Some(source),
            Self::Document { source, .. } => Some(source),
            Self::Inheritance { source } => Some(source),
            Self::InvalidId { .. } | Self::InvalidPath { .. } => None,
        }
    }
}

/// Writes `profile` into `game_root` and returns what it left there.
///
/// The parent version document must already exist. The returned id names the
/// resolved profile and the client JAR that installation will prepare for it.
pub fn place(game_root: &GameDir, profile: &LoaderProfile) -> Result<Placed, PlaceError> {
    check_id(&profile.version_id)?;
    let document = game_root.version_path(&profile.version_id, VersionPath::Document);
    let files = embedded_paths(profile)?;
    let bytes = resolve_document(game_root, profile)?;
    write_embedded(game_root, files)?;
    write(&document, &bytes)?;

    Ok(Placed {
        version_id: profile.version_id.clone(),
        document,
        files: profile.files.len(),
    })
}

pub(crate) fn embedded_paths(profile: &LoaderProfile) -> Result<Vec<(PathBuf, &[u8])>, PlaceError> {
    profile
        .files
        .iter()
        .map(|file| {
            safe_relative(&file.path)
                .map(|path| (path, file.bytes.as_slice()))
                .ok_or_else(|| PlaceError::InvalidPath {
                    path: file.path.clone(),
                })
        })
        .collect()
}

pub(crate) fn write_embedded(
    game_root: &GameDir,
    files: Vec<(PathBuf, &[u8])>,
) -> Result<(), PlaceError> {
    for (relative, bytes) in files {
        write(&game_root.root().join(relative), bytes)?;
    }
    Ok(())
}

fn resolve_document(game_root: &GameDir, profile: &LoaderProfile) -> Result<Vec<u8>, PlaceError> {
    let document_error = |source| PlaceError::Document {
        id: profile.version_id.clone(),
        source,
    };
    let bytes = axolotl_document(profile).map_err(document_error)?;
    let mut version: Version = serde_json::from_slice(&bytes).map_err(document_error)?;
    if version.id == profile.version_id && version.inherits_from.is_none() {
        // A profile that is already self-contained still needs a jar id: with
        // none it would run from a jar named after itself, and a document that
        // never declares one has no parent to borrow it from.
        if version.jar.is_some() {
            return Ok(bytes.into_owned());
        }
        version.jar = Some(version.id.clone());
        return serde_json::to_vec(&version).map_err(document_error);
    }
    // An installer's id must not equal the vanilla version it inherits from:
    // the document under `versions/<game>/` is that parent, and writing over it
    // would replace vanilla for every profile on the version.
    if version
        .inherits_from
        .as_deref()
        .is_some_and(|parent| parent == profile.version_id)
    {
        return Err(PlaceError::InvalidId {
            id: profile.version_id.clone(),
        });
    }
    version.id.clone_from(&profile.version_id);
    // The resolution below already keeps the profile's jar when it names one
    // and the parent's otherwise, defaulting to the profile's own id last.
    // Overwriting `jar` here would discard the parent's, which is the jar a
    // Fabric or Quilt profile must run.
    let resolved =
        resolve(game_root, version).map_err(|source| PlaceError::Inheritance { source })?;
    serde_json::to_vec(&resolved).map_err(document_error)
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), PlaceError> {
    write_atomic(path, bytes).map_err(|source| PlaceError::Write {
        path: path.to_path_buf(),
        source,
    })
}

/// A version id is a directory name: no separators, no traversal, not empty.
fn check_id(id: &str) -> Result<(), PlaceError> {
    let usable = !matches!(id, "" | "." | "..")
        && id.len() <= MAX_ID_LEN
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+'));
    if usable {
        Ok(())
    } else {
        Err(PlaceError::InvalidId { id: id.to_owned() })
    }
}

/// A loader file's path, checked to stay under the game root.
///
/// The format writes these with `/`, so a backslash is a path from another
/// system rather than a separator to translate, and `..` is refused instead of
/// resolved: a network answer has no business naming anything above the root.
fn safe_relative(path: &str) -> Option<PathBuf> {
    if path.is_empty() || path.starts_with('/') || path.contains(['\\', ':']) {
        return None;
    }
    let mut relative = PathBuf::new();
    for segment in path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return None;
        }
        relative.push(segment);
    }
    Some(relative)
}

/// A loader that is installed and can be launched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderInstalled {
    /// The version id the launch asks for; the document on disk is under it.
    pub version_id: String,
    pub prepared: Prepared,
}

/// Why a loader install stopped.
#[derive(Debug)]
pub enum LoaderInstallError {
    /// The vanilla version underneath the loader could not be acquired.
    Vanilla(String),
    /// The loader's own metadata could not be resolved.
    Provider(axlauncher_spi::LoaderError),
    /// The installer archive could not be acquired.
    Installer(String),
    /// The resolved profile could not be written.
    Place(PlaceError),
    /// The profile on disk could not be read back.
    Document {
        id: String,
        source: axlauncher_launch::version::VersionError,
    },
    /// The files the profile names could not be prepared.
    Prepare(axlauncher_install::prepare::PrepareError),
    /// A file the profile names could not be written.
    Incomplete {
        failure: String,
    },
    /// The profile's processors need a Java runtime this machine lacks.
    Java {
        required: u32,
    },
    /// A processor failed.
    Processors(axlauncher_install::processors::ProcessorError),
    Cancelled,
}

impl fmt::Display for LoaderInstallError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vanilla(message) => formatter.write_str(message),
            Self::Provider(error) => write!(formatter, "cannot resolve the loader: {error}"),
            Self::Installer(error) => {
                write!(formatter, "cannot download the loader installer: {error}")
            }
            Self::Place(error) => write!(formatter, "cannot write the loader profile: {error}"),
            Self::Document { id, source } => {
                write!(formatter, "cannot read loader profile {id}: {source}")
            }
            Self::Prepare(error) => write!(formatter, "cannot prepare the loader's files: {error}"),
            Self::Incomplete { failure } => {
                write!(formatter, "cannot prepare the loader's files: {failure}")
            }
            Self::Java { required } => write!(
                formatter,
                "this loader needs Java {required}, and no matching runtime was found"
            ),
            Self::Processors(error) => {
                write!(formatter, "cannot patch the loader's client: {error}")
            }
            Self::Cancelled => formatter.write_str("Installation cancelled."),
        }
    }
}

impl std::error::Error for LoaderInstallError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Provider(source) => Some(source),
            Self::Place(source) => Some(source),
            Self::Document { source, .. } => Some(source),
            Self::Prepare(source) => Some(source),
            Self::Processors(source) => Some(source),
            Self::Incomplete { .. }
            | Self::Java { .. }
            | Self::Vanilla(_)
            | Self::Installer(_)
            | Self::Cancelled => None,
        }
    }
}

/// A loader install prepares the vanilla version and resolves the loader.
/// It then places the profile as a self-contained document (which
/// resolves what it inherits and needs the parent on disk), and every file the
/// resolved profile names is prepared. Preparing the resolved profile is what
/// keeps the parent's client jar and libraries in the same pass instead of a
/// second one.
///
/// `loader` is supplied by the caller rather than chosen here: this system may
/// not depend on a provider, and which provider serves a kind is a wiring
/// decision.
/// Everything a loader install needs, gathered so the call site reads as one
/// decision rather than seven positional arguments.
pub struct InstallRequest<
    'a,
    N: axlauncher_network_spi::Network,
    D: axlauncher_download_spi::FileDownloader,
    L: axlauncher_spi::ModLoader,
    J: axlauncher_spi::Java,
> {
    pub network: &'a N,
    pub downloader: &'a D,
    pub loader: &'a L,
    pub java: &'a J,
    pub game_root: &'a GameDir,
    pub request: axlauncher_spi::LoaderRequest,
    pub target: &'a axlauncher_launch::Target,
    pub concurrency: usize,
}

impl<N, D, L, J> InstallRequest<'_, N, D, L, J>
where
    N: axlauncher_network_spi::Network,
    D: axlauncher_download_spi::FileDownloader,
    L: axlauncher_spi::ModLoader,
    J: axlauncher_spi::Java,
{
    pub async fn install(
        &self,
        report: impl FnMut(Progress),
    ) -> Result<LoaderInstalled, LoaderInstallError> {
        self.install_cancellable(&Cancellation::default(), report)
            .await
    }

    pub(crate) async fn install_cancellable(
        &self,
        cancel: &Cancellation,
        report: impl FnMut(Progress),
    ) -> Result<LoaderInstalled, LoaderInstallError> {
        let (version, prepared) = tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(LoaderInstallError::Cancelled),
            result = self.prepare(report) => result?,
        };
        self.finish_install(&version, &prepared, cancel).await?;
        Ok(LoaderInstalled {
            version_id: version.id,
            prepared,
        })
    }

    async fn prepare(
        &self,
        mut report: impl FnMut(Progress),
    ) -> Result<(Version, Prepared), LoaderInstallError> {
        let game = &self.request.game_version;
        axlauncher_install::vanilla::check_id(game).map_err(LoaderInstallError::Vanilla)?;
        report(Progress::Version);
        let (vanilla, resolution) = tokio::join!(
            crate::vanilla::ensure_version(self.network, self.game_root, game),
            self.loader.resolve(self.request.clone()),
        );
        vanilla.map_err(LoaderInstallError::Vanilla)?;
        report(Progress::Loader);
        let profile = self
            .profile(resolution.map_err(LoaderInstallError::Provider)?)
            .await?;
        let placed = place(self.game_root, &profile).map_err(LoaderInstallError::Place)?;

        let version = axlauncher_launch::version::load(self.game_root, &placed.version_id)
            .map_err(|source| LoaderInstallError::Document {
                id: placed.version_id.clone(),
                source,
            })?;

        let prepared = crate::prepare::prepare_reporting(
            self.network,
            self.downloader,
            crate::prepare::Placement::shared(self.game_root),
            &version,
            self.target,
            self.concurrency,
            report,
        )
        .await
        .map_err(LoaderInstallError::Prepare)?;

        Ok((version, prepared))
    }

    pub(crate) async fn profile(
        &self,
        resolution: LoaderResolution,
    ) -> Result<LoaderProfile, LoaderInstallError> {
        let (primary, alternate) = match resolution {
            LoaderResolution::Profile(profile) => return Ok(profile),
            LoaderResolution::Installer { primary, alternate } => (primary, alternate),
        };
        let bytes = installer::download(
            self.downloader,
            self.game_root,
            &primary,
            alternate.as_ref(),
        )
        .await?;
        self.loader
            .installer_profile(&bytes, &self.request.game_version)
            .map_err(LoaderInstallError::Provider)
    }

    async fn finish_install(
        &self,
        version: &Version,
        prepared: &Prepared,
        cancel: &Cancellation,
    ) -> Result<(), LoaderInstallError> {
        // A missing tool JAR would mask the error that prevented its download.
        if let Some(failure) = prepared.failures.first() {
            return Err(LoaderInstallError::Incomplete {
                failure: failure.clone(),
            });
        }
        let marker = |error: io::Error| LoaderInstallError::Incomplete {
            failure: format!(
                "Cannot update processor readiness for {}: {error}",
                version.id
            ),
        };
        if version.processors.is_empty() {
            return axlauncher_install::loader::check_files(
                self.game_root,
                &version.id,
                self.target,
            )
            .map_err(|failure| LoaderInstallError::Incomplete { failure });
        }
        let java = processor_java(self.java, version)?;
        let flag = ProcessorMarker::for_version(self.game_root, &version.id);
        let retry = flag.is_incomplete().map_err(marker)?;
        flag.begin().map_err(marker)?;
        crate::processors::run(
            &java,
            self.game_root,
            crate::processors::ProcessorSource {
                minecraft: &self.request.game_version,
                client: None,
            },
            version,
            self.target,
            retry,
            cancel,
        )
        .await
        .map_err(LoaderInstallError::Processors)?;
        axlauncher_install::prepare::check_local_files(
            self.game_root,
            self.game_root.root(),
            version,
            self.target,
        )
        .map_err(|failure| LoaderInstallError::Incomplete { failure })?;
        flag.complete().map_err(marker)
    }
}

/// The patch steps are Java tools, so they run on the runtime the version
/// document asks for, discovered through the Java port. A profile without
/// processors — Fabric and Quilt — never asks for one, which keeps a loader
/// install working on a machine whose only Java is the one the game itself
/// will need.
pub(crate) fn processor_java(
    java: &impl axlauncher_spi::Java,
    version: &Version,
) -> Result<PathBuf, LoaderInstallError> {
    let required = version
        .java_version
        .as_ref()
        .map(|java| java.major)
        .unwrap_or(8);
    java.executable_for(required, axlauncher_spi::JavaMode::Console)
        .ok_or(LoaderInstallError::Java { required })
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/lib/installation/src/loader/lifecycle.rs"]
mod lifecycle_tests;
#[cfg(test)]
#[path = "../../../../../tests/apps/core/lib/installation/src/loader.rs"]
mod tests;
