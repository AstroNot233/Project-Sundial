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

/// A read-only scan of a Minecraft root. An unavailable root stays an error.
pub fn discover(game: &GameDir) -> io::Result<Vec<Instance>> {
    let tree = version_tree(game)?;
    let mut instances = Vec::new();
    for entry in tree.into_iter().flatten() {
        let entry = entry?;
        if !is_real_directory(&entry.metadata()?) {
            continue;
        }
        let Ok(folder) = entry.file_name().into_string() else {
            continue;
        };
        if let Some(instance) = read_instance(game, folder, entry.path()) {
            instances.push(instance);
        }
    }
    instances.sort_by(|left, right| left.folder.cmp(&right.folder));
    Ok(instances)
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
#[path = "../../../../../tests/apps/core/minecraft/instances/src/discovery.rs"]
mod tests;
