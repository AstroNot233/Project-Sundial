// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs::{self, File};
use std::io;
use std::path::PathBuf;

use crate::{DataDir, Document, workspace_games_running};

/// Games and installations use shared access while relocation requires exclusivity.
pub enum WorkspaceAccess {
    Shared,
    Relocate,
}

/// Configuration keeps the lock outside the workspace that can be renamed.
pub fn lock_workspace(data: &DataDir, access: WorkspaceAccess) -> io::Result<File> {
    let directory = workspace_use_dir(data);
    fs::create_dir_all(&directory)?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("workspace.lock"))?;
    match access {
        WorkspaceAccess::Shared => lock.try_lock_shared()?,
        WorkspaceAccess::Relocate => {
            lock.try_lock()?;
            if workspace_games_running(data)? {
                return Err(io::Error::new(
                    io::ErrorKind::ResourceBusy,
                    "A game is still running.",
                ));
            }
        }
    }
    Ok(lock)
}

fn workspace_use_dir(data: &DataDir) -> PathBuf {
    data.document(Document::Locations)
        .with_file_name("workspace-use")
}
