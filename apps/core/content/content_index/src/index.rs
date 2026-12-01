// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axlauncher_storage::{DataDir, DataPath, remove_database_files};
use rusqlite::{Connection, ErrorCode, Transaction, TransactionBehavior};

use crate::clock::{Clock, SystemClock};

mod garbage;
mod icons;
mod read;
mod records;
mod schema;
mod write;

pub use icons::{IconFormat, PreparedIcon};
pub use records::{
    Dependency, DependencyKind, Description, Freshen, Lookup, ProjectRecord, UpdateRecord,
    VersionRecord,
};

const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
static OPEN: Mutex<()> = Mutex::new(());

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

/// Shared metadata with a short-lived SQLite connection per operation.
#[derive(Clone)]
pub struct ContentIndex {
    path: PathBuf,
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
            path: data.path(DataPath::ContentIndex).to_owned(),
            icons: data.path(DataPath::ContentIcons).to_owned(),
            clock,
            random: Arc::new(Mutex::new(random)),
        }
    }

    fn now(&self) -> i64 {
        self.clock.now()
    }

    pub(crate) fn icons(&self) -> &Path {
        &self.icons
    }

    fn ttl(&self, now: i64, ttl: i64) -> i64 {
        crate::clock::expiry(
            now,
            ttl,
            &mut self.random.lock().expect("content index random source"),
        )
    }

    pub(crate) fn connection(&self) -> Result<Connection, IndexError> {
        let _open = OPEN.lock().expect("content index open");
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        match open(&self.path) {
            Err(error) if corrupt(&error) => {
                remove_database_files(&self.path)?;
                open(&self.path).map_err(IndexError::Unavailable)
            }
            result => result.map_err(IndexError::Unavailable),
        }
    }

    pub(crate) fn write<T>(
        &self,
        change: impl FnOnce(&Transaction<'_>, i64) -> Result<T, IndexError>,
    ) -> Result<T, IndexError> {
        let mut connection = self.connection()?;
        let write = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = change(&write, self.now())?;
        write.commit()?;
        Ok(result)
    }
}

fn open(path: &Path) -> rusqlite::Result<Connection> {
    let mut connection = Connection::open(path)?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    connection.pragma_update(None, "journal_mode", "WAL")?;
    connection.pragma_update(None, "synchronous", "NORMAL")?;
    schema::ensure(&mut connection)?;
    Ok(connection)
}

fn corrupt(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
    )
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/content/content_index/src/index.rs"]
mod tests;
