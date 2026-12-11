// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Errors from loader placement and installation.

use std::{fmt, io, path::PathBuf};

use axlauncher_launch::ChainError;

use super::MAX_ID_LEN;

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
