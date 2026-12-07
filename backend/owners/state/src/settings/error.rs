// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{fmt, io, path::PathBuf};

use super::SETTINGS_SCHEMA_VERSION;

#[derive(Debug)]
pub enum SettingsError {
    Read { path: PathBuf, source: io::Error },
    Write { path: PathBuf, source: io::Error },
    Quarantine { path: PathBuf, source: io::Error },
    RefusedSchema { path: PathBuf, found: u32 },
    RefusedUnreadable { path: PathBuf },
    InvalidPreference(io::Error),
    ChangedMemory,
    Locations(crate::locations::LocationsError),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => {
                write!(formatter, "cannot read {}: {source}", path.display())
            }
            Self::Write { path, source } => {
                write!(formatter, "cannot write {}: {source}", path.display())
            }
            Self::Quarantine { path, source } => {
                write!(formatter, "cannot move {} aside: {source}", path.display())
            }
            Self::RefusedSchema { path, found } => write!(
                formatter,
                "{} uses schema {found}; this build writes schema {SETTINGS_SCHEMA_VERSION}",
                path.display()
            ),
            Self::RefusedUnreadable { path } => {
                write!(
                    formatter,
                    "{} is unreadable; refusing to replace it",
                    path.display()
                )
            }
            Self::ChangedMemory => write!(
                formatter,
                "The global memory setting changed. Reopen the editor to continue."
            ),
            Self::InvalidPreference(error) => error.fmt(formatter),
            Self::Locations(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for SettingsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. }
            | Self::Write { source, .. }
            | Self::Quarantine { source, .. }
            | Self::InvalidPreference(source) => Some(source),
            Self::Locations(error) => Some(error),
            _ => None,
        }
    }
}
