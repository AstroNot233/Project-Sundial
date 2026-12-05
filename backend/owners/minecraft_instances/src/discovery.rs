// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};
use std::{fs, io};

use axlauncher_launch::version::{self, VersionError};
use axlauncher_storage::{GameDir, GameLayout, is_real_directory};

use crate::{ContentLocation, Game, Settings, identification, sidecar};

/// An entry in a Minecraft root, including local issues that affect its use.
#[derive(Debug, Clone)]
pub struct Instance {
    folder: String,
    directory: PathBuf,
    game: Game,
    settings: Settings,
    issues: Vec<String>,
}

impl Instance {
    pub fn folder(&self) -> &str {
        &self.folder
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn working_directory<'root>(&'root self, root: &'root GameDir) -> &'root Path {
        if self.settings.isolated() {
            self.directory()
        } else {
            root.root()
        }
    }

    pub fn game(&self) -> &Game {
        &self.game
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn issues(&self) -> &[String] {
        &self.issues
    }

    pub fn content(&self, root: &GameDir) -> ContentLocation {
        ContentLocation::new(
            root.clone(),
            self.folder.clone(),
            self.working_directory(root).to_owned(),
        )
    }
}

/// Instances and entry-level errors from reading one root.
#[derive(Debug, Default)]
pub struct Discovery {
    instances: Vec<Instance>,
    issues: Vec<String>,
}

impl Discovery {
    pub fn into_parts(self) -> (Vec<Instance>, Vec<String>) {
        (self.instances, self.issues)
    }

    fn record_issue(&mut self, path: &Path, error: io::Error) {
        if error.kind() != io::ErrorKind::NotFound {
            self.issues
                .push(format!("Cannot read {}: {error}", path.display()));
        }
    }
}

/// A read-only scan of a Minecraft root. An unavailable root stays an error.
pub fn discover(game: &GameDir) -> io::Result<Discovery> {
    let tree = version_tree(game)?;
    Ok(scan_entries(game, tree.into_iter().flatten()))
}

fn scan_entries(
    game: &GameDir,
    entries: impl IntoIterator<Item = io::Result<fs::DirEntry>>,
) -> Discovery {
    let mut scan = Discovery::default();
    for entry in entries {
        let Ok(entry) = entry.map_err(|error| scan.record_issue(game.versions(), error)) else {
            continue;
        };
        let path = entry.path();
        match read_entry(game, &path) {
            Ok(Some(instance)) => scan.instances.push(instance),
            Ok(None) => (),
            Err(error) => scan.record_issue(&path, error),
        }
    }
    scan.instances
        .sort_by(|left, right| left.folder.cmp(&right.folder));
    scan
}

fn read_entry(game: &GameDir, path: &Path) -> io::Result<Option<Instance>> {
    if !is_real_directory(&path.symlink_metadata()?) {
        return Ok(None);
    }
    let Some(folder) = path.file_name().and_then(|name| name.to_str()) else {
        return Ok(None);
    };
    Ok(read_instance(game, folder.to_owned(), path.to_owned()))
}

fn version_tree(game: &GameDir) -> io::Result<Option<fs::ReadDir>> {
    if !matches!(game.layout(), GameLayout::Minecraft { .. }) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a Minecraft layout.",
        ));
    }
    if !game.root().metadata()?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    match game.versions().symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
        Ok(metadata) if is_real_directory(&metadata) => fs::read_dir(game.versions()).map(Some),
        Ok(_) => Err(io::ErrorKind::NotADirectory.into()),
    }
}

fn read_instance(root: &GameDir, folder: String, directory: PathBuf) -> Option<Instance> {
    let mut issues = Vec::new();
    let game = match version::load(root, &folder) {
        Ok(version) => {
            let (game, issue) = identification::identify(root, &folder, version);
            issues.extend(issue.map(|error| error.to_string()));
            game
        }
        Err(VersionError::Read { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
            return None;
        }
        Err(error) => {
            issues.push(error.to_string());
            Game::default()
        }
    };
    let settings = capture(sidecar::read(&directory), &mut issues);
    Some(Instance {
        folder,
        directory,
        game,
        settings,
        issues,
    })
}

fn capture<T: Default>(result: Result<T, impl std::fmt::Display>, issues: &mut Vec<String>) -> T {
    result.unwrap_or_else(|error| {
        issues.push(error.to_string());
        T::default()
    })
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/minecraft_instances/src/discovery.rs"]
mod tests;
