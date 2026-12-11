// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_launch::{
    JarReader,
    chain::{self, ChainError},
    version::{self, Version},
};
use axlauncher_mc_version::{forge_identity, neoforge_game};
use axlauncher_storage::{GameDir, VersionPath};
use serde::Deserialize;

/// The known parts of an installed game's identity.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Game {
    minecraft: Option<String>,
    loader: Option<Loader>,
    optifine: bool,
}

impl Game {
    pub fn minecraft(&self) -> Option<&str> {
        self.minecraft.as_deref()
    }

    pub fn loader(&self) -> Option<&Loader> {
        self.loader.as_ref()
    }

    pub fn uses_optifine(&self) -> bool {
        self.optifine
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loader {
    pub kind: LoaderKind,
    pub build: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoaderKind {
    Fabric,
    Quilt,
    Forge,
    NeoForge,
}

#[derive(Deserialize)]
struct ClientVersion {
    #[serde(rename = "clientVersion")]
    client_version: Option<serde_json::Value>,
}

pub(super) fn identify(
    game: &GameDir,
    folder: &str,
    version: Version,
) -> (Game, Option<ChainError>) {
    let own_jar = version.jar.clone().unwrap_or_else(|| folder.to_owned());
    let own_loader = identify_loader(&version);
    let own_optifine = version.uses_optifine();
    let declared_parent = version
        .inherits_from
        .clone()
        .filter(|id| axlauncher_domain::is_version_id(id));
    let (ancestor, jar, loader, optifine, issue) =
        match chain::resolve_for_folder(game, folder, version) {
            Ok((resolved, ancestor)) => {
                let jar = resolved.jar_id().to_owned();
                (
                    ancestor,
                    jar,
                    identify_loader(&resolved),
                    resolved.uses_optifine(),
                    None,
                )
            }
            Err(issue) => (None, own_jar, own_loader, own_optifine, Some(issue)),
        };
    let (loader, encoded_base) = loader;
    let minecraft = ancestor
        .or(declared_parent.filter(|parent| missing_parent(game, parent, issue.as_ref())))
        .or_else(|| client_version(game, folder))
        .or_else(|| JarReader.game_id(&game.version_path(&jar, VersionPath::ClientJar)))
        .or(encoded_base);
    (
        Game {
            minecraft,
            loader,
            optifine,
        },
        issue,
    )
}

fn missing_parent(game: &GameDir, parent: &str, issue: Option<&ChainError>) -> bool {
    matches!(issue, Some(ChainError::Document { source: version::VersionError::Read { path, source } })
        if source.kind() == std::io::ErrorKind::NotFound
            && *path == game.version_path(parent, VersionPath::Document))
}

fn client_version(game: &GameDir, folder: &str) -> Option<String> {
    let value = version::read_document::<ClientVersion>(game, folder)
        .ok()?
        .client_version?;
    let id = value.as_str()?;
    axlauncher_domain::is_version_id(id).then(|| id.to_owned())
}

fn identify_loader(version: &Version) -> (Option<Loader>, Option<String>) {
    version
        .libraries
        .iter()
        .rev()
        .find_map(|library| loader_coordinate(&library.name))
        .map_or((None, None), |(loader, base)| (Some(loader), base))
}

#[axlauncher_attributes::compat_scope]
fn loader_coordinate(coordinate: &str) -> Option<(Loader, Option<String>)> {
    let mut parts = coordinate.split('@').next()?.split(':');
    let (group, artifact, build) = (parts.next()?, parts.next()?, parts.next()?);
    let (kind, build, base) = match (group, artifact) {
        ("net.fabricmc", "fabric-loader") => (LoaderKind::Fabric, build, None),
        ("org.quiltmc", "quilt-loader") => (LoaderKind::Quilt, build, None),
        ("net.minecraftforge", "forge" | "fmlloader") => {
            let identity = forge_identity(build);
            let forge = identity.map_or(build, |(_, forge)| forge);
            (
                LoaderKind::Forge,
                forge,
                identity.map(|(game, _)| game.to_owned()),
            )
        }
        ("net.neoforged", "neoforge" | "fmlloader") => {
            (LoaderKind::NeoForge, build, neoforge_game(build))
        }
        #[compat(
            reason = "NeoForge 1.20.1 published its loader artifact under net.neoforged:forge before moving to net.neoforged:neoforge in 1.20.2",
            remove_when = "Minecraft 1.20.1 NeoForge support is dropped"
        )]
        ("net.neoforged", "forge") => (LoaderKind::NeoForge, build, neoforge_game(build)),
        _ => return None,
    };
    (!build.is_empty()).then(|| {
        (
            Loader {
                kind,
                build: build.to_owned(),
            },
            base,
        )
    })
}
