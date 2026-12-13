// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axlauncher_storage::{DataDir, DataPath};
use rusqlite::{Connection, Transaction, TransactionBehavior};

use crate::clock::{Clock, SystemClock};

mod columns;
mod database;
mod garbage;
mod icons;
mod identities;
mod read;
mod records;
mod schema;
mod write;

pub use icons::{IconFormat, PreparedIcon};
pub use records::{
    CatalogMatch, Dependency, DependencyKind, Description, FileRecord, Freshen, InstalledMatch,
    Lookup, ProjectRecord, ProviderMatches, UpdateKey, UpdateRecord, UpgradeVersions,
    VersionRecord,
};

#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error("content index is unavailable")]
    Unavailable(#[source] rusqlite::Error),
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("content metadata references a missing or unrelated record")]
    Incomplete,
}

/// Shared content metadata in the machine cache.
#[derive(Clone)]
pub struct ContentIndex {
    database: database::Database,
    icons: PathBuf,
    clock: Arc<dyn Clock>,
    random: Arc<Mutex<fastrand::Rng>>,
}

impl ContentIndex {
    pub fn new(data: &DataDir) -> Self {
        Self::with_clock(data, Arc::new(SystemClock), fastrand::Rng::new())
    }

    pub fn with_clock(data: &DataDir, clock: Arc<dyn Clock>, random: fastrand::Rng) -> Self {
        Self {
            database: database::Database::new(data.path(DataPath::ContentIndex)),
            icons: icons::index_root(
                data.path(DataPath::ContentIcons),
                data.path(DataPath::ContentIndex),
            ),
            clock,
            random: Arc::new(Mutex::new(random)),
        }
    }

    /// One connection for a synchronous unit of index work.
    pub fn session(&self) -> Result<IndexSession<'_>, IndexError> {
        Ok(IndexSession {
            icons: &self.icons,
            clock: self.clock.as_ref(),
            random: &self.random,
            connection: self.database.connect()?,
        })
    }
}

/// A connection shared by the queries and transactions of one unit of work.
pub struct IndexSession<'a> {
    icons: &'a Path,
    clock: &'a dyn Clock,
    random: &'a Mutex<fastrand::Rng>,
    connection: Connection,
}

impl IndexSession<'_> {
    fn now(&self) -> i64 {
        self.clock.now()
    }

    fn icons(&self) -> &Path {
        self.icons
    }

    fn ttl(&self, now: i64, ttl: i64) -> i64 {
        crate::clock::expiry(
            now,
            ttl,
            &mut self.random.lock().expect("content index random source"),
        )
    }

    pub(crate) fn write<T>(
        &self,
        change: impl FnOnce(&Transaction<'_>, i64) -> Result<T, IndexError>,
    ) -> Result<T, IndexError> {
        let write = Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate)?;
        let result = change(&write, self.now())?;
        write.commit()?;
        Ok(result)
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/content/content_index/src/index.rs"]
mod tests;
