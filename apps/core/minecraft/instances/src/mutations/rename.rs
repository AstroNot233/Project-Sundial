// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use axlauncher_launch::version::{self, VersionError};
use axlauncher_storage::{
    AtomicFile, GameDir, VersionPath, move_instance_folder, reserve_instance_move,
};
use same_file::is_same_file;
use serde_json::{Map, Value};

use super::same_folder;

pub(super) fn rename(
    game: &GameDir,
    old: &str,
    directory: &Path,
    name: &str,
) -> io::Result<PathBuf> {
    let destination = game.versions().join(name);
    let mut moves = Vec::new();
    let mut document = None;
    if let Some((source, bytes)) = edited_document(game, old, name)? {
        let target = local_path(game, directory, name, VersionPath::Document)?;
        moves.push((source, target.clone()));
        document = Some((target, bytes));
    }
    for kind in [VersionPath::ClientJar, VersionPath::LocalNatives] {
        let source = game.version_path(old, kind);
        match source.symlink_metadata() {
            Ok(_) => moves.push((source, local_path(game, directory, name, kind)?)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
    }
    let document = document
        .map(|(target, bytes)| {
            Ok::<_, io::Error>((
                destination.join(target.file_name().ok_or(io::ErrorKind::InvalidInput)?),
                bytes,
            ))
        })
        .transpose()?;
    let mut completed = Vec::new();
    let result = (|| {
        for (source, target) in &moves {
            move_entry(source, target)?;
            completed.push((source, target));
        }
        move_entry(directory, &destination)?;
        if let Some((target, bytes)) = document
            && let Err(error) = replace_document(&target, &bytes)
        {
            return Err(restore_entry(&destination, directory, error));
        }
        Ok(())
    })();
    if let Err(mut error) = result {
        for (source, target) in completed.into_iter().rev() {
            error = restore_entry(target, source, error);
        }
        return Err(error);
    }
    Ok(destination)
}

fn restore_entry(from: &Path, to: &Path, error: io::Error) -> io::Error {
    match move_entry(from, to) {
        Ok(()) => error,
        Err(rollback) => combined(error, rollback),
    }
}

fn edited_document(
    game: &GameDir,
    old: &str,
    name: &str,
) -> io::Result<Option<(PathBuf, Vec<u8>)>> {
    let path = match version::document_path(game, old) {
        Ok(path) => path,
        Err(VersionError::Read { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
            return Ok(None);
        }
        Err(error) => return Err(io::Error::other(error)),
    };
    let mut document: Map<String, Value> = serde_json::from_slice(&fs::read(&path)?)?;
    document.insert("id".into(), name.into());
    if let Some(jar) = document.get_mut("jar")
        && let Some(id) = jar.as_str()
        && same_folder(game, id, old)?
    {
        *jar = name.into();
    }
    Ok(Some((path, serde_json::to_vec_pretty(&document)?)))
}

fn local_path(
    game: &GameDir,
    directory: &Path,
    name: &str,
    kind: VersionPath,
) -> io::Result<PathBuf> {
    let path = game.version_path(name, kind);
    Ok(directory.join(path.file_name().ok_or(io::ErrorKind::InvalidInput)?))
}

fn replace_document(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut replacement = AtomicFile::new(path)?;
    replacement.file().write_all(bytes)?;
    replacement.commit(path)
}

fn move_entry(source: &Path, destination: &Path) -> io::Result<()> {
    if source == destination {
        return Ok(());
    }
    match is_same_file(source, destination) {
        Ok(true) => (),
        Ok(false) => return move_instance_folder(source, destination),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return move_instance_folder(source, destination);
        }
        Err(error) => return Err(error),
    }
    // Claim case-only names through a vacant sibling on case-insensitive filesystems.
    let (holding, _lock) = reserve_instance_move(source)?;
    move_instance_folder(source, &holding)?;
    if let Err(error) = move_instance_folder(&holding, destination) {
        if let Err(rollback) = move_instance_folder(&holding, source) {
            return Err(combined(error, rollback));
        }
        return Err(error);
    }
    Ok(())
}

fn combined(error: io::Error, rollback: io::Error) -> io::Error {
    io::Error::other(format!(
        "Could not rename the version ({error}) or restore its original paths ({rollback})."
    ))
}
