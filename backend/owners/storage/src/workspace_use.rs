// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs::{self, File};
use std::io;
use std::path::PathBuf;

use sysinfo::{Pid, ProcessesToUpdate, System};

use crate::{DataDir, Document};

/// Games and installations use shared access while relocation requires exclusivity.
pub enum WorkspaceAccess {
    Shared,
    Relocate,
}

/// Configuration keeps the lock outside the workspace that can be renamed.
pub fn lock_workspace(data: &DataDir, access: WorkspaceAccess) -> io::Result<File> {
    let directory = game_records(data);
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
            if has_running_games(data, true)? {
                return Err(io::Error::new(
                    io::ErrorKind::ResourceBusy,
                    "A game is still running.",
                ));
            }
        }
    }
    Ok(lock)
}

/// A live game remains visible to a later launcher even if this launcher exits first.
pub fn record_workspace_game(data: &DataDir, id: u32) -> io::Result<()> {
    let pid = Pid::from_u32(id);
    let system = refreshed(&[pid])?;
    let process = system.process(pid).ok_or(io::ErrorKind::NotFound)?;
    let record = game_records(data).join(format!("game-{id}-{}", process.start_time()));
    File::options()
        .write(true)
        .create_new(true)
        .open(record)?
        .sync_all()
}

/// A read-only probe for games that can outlive the launcher that started them.
pub fn workspace_games_running(data: &DataDir) -> io::Result<bool> {
    has_running_games(data, false)
}

fn has_running_games(data: &DataDir, prune: bool) -> io::Result<bool> {
    let entries = match fs::read_dir(game_records(data)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let mut records = Vec::new();
    for entry in entries {
        let entry = entry?;
        if let Some((pid, started)) = game_identity(&entry.file_name().to_string_lossy()) {
            records.push((entry.path(), pid, started));
        }
    }
    let pids = records.iter().map(|(_, pid, _)| *pid).collect::<Vec<_>>();
    if pids.is_empty() {
        return Ok(false);
    }
    let system = refreshed(&pids)?;
    let mut running = false;
    for (path, pid, started) in records {
        if system
            .process(pid)
            .is_some_and(|process| process.start_time() == started)
        {
            running = true;
        } else if prune {
            fs::remove_file(path)?;
        }
    }
    Ok(running)
}

fn game_identity(name: &str) -> Option<(Pid, u64)> {
    let (pid, started) = name.strip_prefix("game-")?.split_once('-')?;
    Some((Pid::from_u32(pid.parse().ok()?), started.parse().ok()?))
}

fn refreshed(pids: &[Pid]) -> io::Result<System> {
    let mut system = System::new().map_err(io::Error::other)?;
    system.refresh_processes(ProcessesToUpdate::Some(pids), true);
    Ok(system)
}

fn game_records(data: &DataDir) -> PathBuf {
    data.document(Document::Locations)
        .with_file_name("workspace-use")
}
