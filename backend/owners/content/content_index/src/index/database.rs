// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, LazyLock, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use axlauncher_storage::remove_database_files;
use rusqlite::{Connection, ErrorCode, OpenFlags};

use super::{IndexError, schema};

const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
static INITIALIZATIONS: LazyLock<Mutex<HashMap<PathBuf, Arc<Initialization>>>> =
    LazyLock::new(Mutex::default);

#[derive(Default)]
struct Initialization {
    verified: AtomicBool,
    exclusive: Mutex<()>,
}

#[derive(Clone)]
pub(super) struct Database {
    path: PathBuf,
    initialization: Arc<Initialization>,
}

impl Database {
    pub(super) fn new(path: &Path) -> Self {
        let mut paths = INITIALIZATIONS.lock().expect("content index paths");
        Self {
            path: path.to_owned(),
            initialization: paths.entry(path.to_owned()).or_default().clone(),
        }
    }

    pub(super) fn connect(&self) -> Result<Connection, IndexError> {
        if let Some(connection) = self.open_verified()? {
            return Ok(connection);
        }
        self.initialize()
    }

    fn open_verified(&self) -> Result<Option<Connection>, IndexError> {
        if !self.initialization.verified.load(Ordering::Acquire) {
            return Ok(None);
        }
        match self.open_existing() {
            Ok(connection) => Ok(Some(connection)),
            Err(error) if corrupt(&error) || self.missing(&error)? => Ok(None),
            Err(error) => Err(IndexError::Unavailable(error)),
        }
    }

    fn open_existing(&self) -> rusqlite::Result<Connection> {
        let flags = OpenFlags::default() & !OpenFlags::SQLITE_OPEN_CREATE;
        configure(Connection::open_with_flags(&self.path, flags)?)
    }

    fn missing(&self, error: &rusqlite::Error) -> Result<bool, IndexError> {
        Ok(error.sqlite_error_code() == Some(ErrorCode::CannotOpen) && !self.path.try_exists()?)
    }

    fn initialize(&self) -> Result<Connection, IndexError> {
        let _guard = self
            .initialization
            .exclusive
            .lock()
            .expect("content index initialization");
        if let Some(connection) = self.open_verified()? {
            return Ok(connection);
        }
        self.initialization.verified.store(false, Ordering::Release);
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let connection = match self.open_initialized() {
            Err(error) if corrupt(&error) => {
                remove_database_files(&self.path)?;
                self.open_initialized()
            }
            result => result,
        }
        .map_err(IndexError::Unavailable)?;
        self.initialization.verified.store(true, Ordering::Release);
        Ok(connection)
    }

    fn open_initialized(&self) -> rusqlite::Result<Connection> {
        let connection = Connection::open(&self.path)?;
        connection.busy_timeout(BUSY_TIMEOUT)?;
        let connection = schema::ensure(connection)?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        Ok(connection)
    }
}

fn configure(connection: Connection) -> rusqlite::Result<Connection> {
    connection.busy_timeout(BUSY_TIMEOUT)?;
    connection.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(connection)
}

fn corrupt(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
    )
}
