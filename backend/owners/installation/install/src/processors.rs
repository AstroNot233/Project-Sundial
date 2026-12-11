// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Installer templates and generated file checks shared by readiness and execution.

use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

use axlauncher_launch::{
    Version, chain,
    version::{DataEntry, Processor},
};
use axlauncher_spi::{LoaderInstaller, LoaderProfile, ModLoader};
use axlauncher_storage::{GameDir, VersionPath};

mod outputs;
mod templates;

pub use outputs::Output;
use outputs::output_paths;
use templates::{launcher_data, library_path, resolve_template};

const CLIENT: &str = "client";

/// The cached Maven installers for one registered game tree.
pub struct InstallerCache<'a>(&'a GameDir);

impl<'a> InstallerCache<'a> {
    pub fn new(game: &'a GameDir) -> Self {
        Self(game)
    }

    /// Installed Forge and NeoForge outputs verified from the available installer recipe.
    pub fn verify(
        &self,
        folder: &str,
        minecraft: &str,
        loader: &impl ModLoader,
        candidates: &[LoaderInstaller],
    ) -> Result<(), String> {
        let Some(profile) = self.load(minecraft, loader, candidates)? else {
            return Ok(());
        };
        let Some(recipe) = profile.installer_recipe else {
            return Ok(());
        };
        let mut version =
            chain::load_resolved(self.0, folder).map_err(|error| error.to_string())?;
        apply_recipe(&mut version, &recipe).map_err(|error| error.to_string())?;
        verify_outputs(self.0, minecraft, &version).map_err(|error| error.to_string())
    }

    /// An available local installer, if the matching Maven file already exists.
    pub fn load(
        &self,
        minecraft: &str,
        loader: &impl ModLoader,
        candidates: &[LoaderInstaller],
    ) -> Result<Option<LoaderProfile>, String> {
        for installer in candidates {
            let file = std::path::Path::new(&installer.path);
            let path = installer_path(self.0, file)?;
            let bytes = match fs::read(&path) {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(format!("Cannot read {}: {error}", path.display())),
            };
            return loader
                .installer_profile(&bytes, minecraft)
                .map(Some)
                .map_err(|error| format!("Cannot parse {}: {error}", path.display()));
        }
        Ok(None)
    }
}

fn installer_path(game: &GameDir, file: &Path) -> Result<PathBuf, String> {
    if file
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
    {
        return Ok(game.libraries().join(file));
    }
    Err("Invalid local installer path.".into())
}

fn apply_recipe(version: &mut Version, recipe: &[u8]) -> serde_json::Result<()> {
    #[derive(serde::Deserialize)]
    struct Recipe {
        #[serde(default)]
        processors: Vec<Processor>,
        #[serde(default)]
        data: BTreeMap<String, DataEntry>,
    }
    let recipe: Recipe = serde_json::from_slice(recipe)?;
    version.processors = recipe.processors;
    version.data.extend(recipe.data);
    Ok(())
}

fn verify_outputs(game: &GameDir, base: &str, version: &Version) -> Result<(), ProcessorError> {
    use std::fmt::Write as _;
    let files = ProcessorFiles::new(game, version, base, None);
    let mut missing = String::new();
    let outputs = version
        .processors
        .iter()
        .filter(|processor| ProcessorFiles::applies(processor))
        .map(|processor| files.outputs(processor));
    for batch in outputs {
        for error in batch?
            .into_iter()
            .filter_map(|output| output.verify().err())
        {
            writeln!(&mut missing, "{error}").expect("write to a string");
        }
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(ProcessorError::MissingOutputs(missing))
    }
}

/// The tool, argument and output paths resolved for one client recipe.
pub struct ProcessorFiles<'a> {
    game: &'a GameDir,
    version: &'a Version,
    values: Vec<(&'static str, OsString)>,
}

impl<'a> ProcessorFiles<'a> {
    pub fn new(
        game: &'a GameDir,
        version: &'a Version,
        base: &str,
        staged_client: Option<&Path>,
    ) -> Self {
        let client = game.version_path(version.jar_id(), VersionPath::ClientJar);
        let values = launcher_data(
            game.root(),
            base,
            game.libraries(),
            staged_client.unwrap_or(&client),
        );
        Self {
            game,
            version,
            values,
        }
    }

    pub fn applies(processor: &Processor) -> bool {
        processor
            .sides
            .as_ref()
            .is_none_or(|sides| sides.iter().any(|side| side == CLIENT))
    }

    pub fn library(&self, coordinate: &str) -> Result<PathBuf, ProcessorError> {
        library_path(self.game.libraries(), coordinate).ok_or_else(|| ProcessorError::ToolMissing {
            coordinate: coordinate.to_owned(),
        })
    }

    pub fn arguments(&self, processor: &Processor) -> Result<Vec<OsString>, ProcessorError> {
        processor
            .args
            .iter()
            .map(|arg| resolve_template(arg, self.game.libraries(), self.version, &self.values))
            .collect()
    }

    pub fn outputs(&self, processor: &Processor) -> Result<Vec<Output>, ProcessorError> {
        output_paths(processor, self.game, self.version, &self.values)
    }
}

/// Why the patch stage stopped.
#[derive(Debug)]
pub enum ProcessorError {
    /// A tool could not be located under `libraries`.
    ToolMissing {
        /// The coordinate the profile named.
        coordinate: String,
    },
    /// A tool's manifest could not be read or names no entry point.
    ToolUnreadable {
        /// The tool's jar.
        path: PathBuf,
        /// What went wrong.
        reason: String,
    },
    /// A tool exited non-zero.
    Failed {
        /// The coordinate whose run failed.
        coordinate: String,
        /// The exit code, when the tool returned one.
        code: Option<i32>,
        /// The first few kilobytes written by the tool to standard error.
        diagnostics: String,
    },
    /// The tool could not be started.
    Spawn {
        /// The executable that could not be started.
        program: PathBuf,
        /// Why.
        source: io::Error,
    },
    Cancelled,
    MissingOutputs(String),
    Output {
        path: PathBuf,
        reason: String,
    },
}

impl std::fmt::Display for ProcessorError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ToolMissing { coordinate } => {
                write!(formatter, "no jar for processor {coordinate}")
            }
            Self::ToolUnreadable { path, reason } => {
                write!(formatter, "cannot read {}: {reason}", path.display())
            }
            Self::Failed {
                coordinate,
                code,
                diagnostics,
            } => describe_failure(formatter, coordinate, *code, diagnostics),
            Self::Spawn { program, source } => {
                write!(formatter, "cannot start {}: {source}", program.display())
            }
            Self::Cancelled => formatter.write_str("Installation cancelled."),
            Self::MissingOutputs(outputs) => formatter.write_str(outputs.trim_end()),
            Self::Output { path, reason } => write!(formatter, "{}: {reason}", path.display()),
        }
    }
}

fn describe_failure(
    formatter: &mut std::fmt::Formatter<'_>,
    coordinate: &str,
    code: Option<i32>,
    diagnostics: &str,
) -> std::fmt::Result {
    match code {
        Some(code) => write!(formatter, "processor {coordinate} exited with {code}")?,
        None => write!(formatter, "processor {coordinate} was terminated")?,
    }
    if !diagnostics.is_empty() {
        write!(formatter, "\n{diagnostics}")?;
    }
    Ok(())
}

impl std::error::Error for ProcessorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spawn { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/installation/install/src/processors.rs"]
mod tests;
