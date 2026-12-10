// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Published artifact versions from the Forge and NeoForge Maven indexes.

use axlauncher_mc_version::{MavenArtifact, MavenBuilds, MavenTarget};
use axlauncher_network_spi::{FetchError, FetchKind, Network};
use axlauncher_spi::{LoaderError, LoaderInstaller, LoaderKind};
use serde::Deserialize;

use crate::library;

const NOT_FOUND: u16 = 404;
const FORGE: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge";
const NEOFORGE: &str = "https://maven.neoforged.net/releases/net/neoforged/neoforge";
#[axlauncher_attributes::compat(
    reason = "NeoForge 1.20.1 published installers under net.neoforged:forge before moving to net.neoforged:neoforge in 1.20.2",
    remove_when = "Minecraft 1.20.1 NeoForge support is dropped"
)]
const NEOFORGE_1201: &str = "https://maven.neoforged.net/releases/net/neoforged/forge";

#[derive(Deserialize)]
#[serde(rename = "metadata")]
struct Metadata {
    versioning: Versioning,
}

#[derive(Deserialize)]
struct Versioning {
    versions: Versions,
}

#[derive(Deserialize)]
struct Versions {
    #[serde(rename = "version", default)]
    entries: Vec<String>,
}

pub(super) fn target(loader: LoaderKind, game: &str) -> Result<MavenTarget<'_>, LoaderError> {
    MavenTarget::classify(loader, game).ok_or_else(|| no_versions(loader, game))
}

pub(super) fn installer(
    target: &MavenTarget<'_>,
    coordinate: &str,
) -> Result<LoaderInstaller, LoaderError> {
    let (root, group, name) = repository(target.artifact());
    let path = library::path(
        target.loader(),
        &format!("{group}:{name}:{coordinate}:installer"),
    )?;
    Ok(LoaderInstaller {
        url: format!("{root}/{coordinate}/{name}-{coordinate}-installer.jar"),
        sha1: None,
        path,
    })
}

pub(super) async fn locate(
    network: &impl Network,
    target: &MavenTarget<'_>,
    coordinate: &str,
) -> Result<LoaderInstaller, LoaderError> {
    let mut installer = installer(target, coordinate)?;
    installer.sha1 = published_sha1(network, target.loader(), &installer.url).await?;
    Ok(installer)
}

enum Sidecar {
    Missing,
    Error(LoaderError),
}

pub(super) async fn published_sha1(
    network: &impl Network,
    loader: LoaderKind,
    url: &str,
) -> Result<Option<String>, LoaderError> {
    let result = network
        .fetch_with(
            &format!("{url}.sha1"),
            FetchKind::UnverifiedMetadata,
            |response| parse_sha1(loader, response),
        )
        .await;
    match result {
        Ok(sha1) => Ok(Some(sha1)),
        Err(Sidecar::Missing) => Ok(None),
        Err(Sidecar::Error(error)) => Err(error),
    }
}

fn parse_sha1(
    loader: LoaderKind,
    response: Result<Vec<u8>, FetchError>,
) -> Result<String, Sidecar> {
    let bytes = match response {
        Ok(bytes) => bytes,
        Err(FetchError::Rejected {
            status: NOT_FOUND, ..
        }) => return Err(Sidecar::Missing),
        Err(source) => return Err(Sidecar::Error(LoaderError::Unavailable { loader, source })),
    };
    let digest = bytes
        .split(|byte| byte.is_ascii_whitespace())
        .find(|token| !token.is_empty());
    let digest = digest
        .filter(|token| token.len() == 40 && token.iter().all(u8::is_ascii_hexdigit))
        .ok_or_else(|| {
            Sidecar::Error(LoaderError::Malformed {
                loader,
                reason: "an invalid installer SHA-1".into(),
            })
        })?;
    Ok(digest
        .iter()
        .map(|byte| char::from(byte.to_ascii_lowercase()))
        .collect())
}

#[axlauncher_attributes::compat_scope]
fn repository(artifact: MavenArtifact) -> (&'static str, &'static str, &'static str) {
    match artifact {
        MavenArtifact::Forge => (FORGE, "net.minecraftforge", "forge"),
        MavenArtifact::NeoForge => (NEOFORGE, "net.neoforged", "neoforge"),
        #[compat(
            reason = "NeoForge 1.20.1 published installers under net.neoforged:forge before moving to net.neoforged:neoforge in 1.20.2",
            remove_when = "Minecraft 1.20.1 NeoForge support is dropped"
        )]
        MavenArtifact::NeoForge1201 => (NEOFORGE_1201, "net.neoforged", "forge"),
    }
}

pub(super) async fn fetch_builds<T>(
    network: &impl Network,
    target: &MavenTarget<'_>,
    accept: impl Fn(MavenBuilds) -> Result<T, LoaderError>,
) -> Result<T, LoaderError> {
    let loader = target.loader();
    let (root, _, _) = repository(target.artifact());
    let url = format!("{root}/maven-metadata.xml");
    network
        .fetch_with(&url, FetchKind::UnverifiedMetadata, |response| {
            let bytes = response.map_err(|source| LoaderError::Unavailable { loader, source })?;
            let document: Metadata =
                quick_xml::de::from_reader(bytes.as_slice()).map_err(|error| {
                    LoaderError::Malformed {
                        loader,
                        reason: format!("an invalid Maven version list: {error}"),
                    }
                })?;
            let builds = target.builds(document.versioning.versions.entries);
            if builds.is_empty() {
                return Err(no_versions(loader, target.game()));
            }
            accept(builds)
        })
        .await
}

pub(super) async fn resolve(
    network: &impl Network,
    target: &MavenTarget<'_>,
    requested: Option<&str>,
) -> Result<String, LoaderError> {
    fetch_builds(network, target, |builds| {
        let build = if let Some(version) = requested {
            builds
                .find(version)
                .ok_or_else(|| LoaderError::UnknownVersion {
                    loader: target.loader(),
                    version: version.to_owned(),
                })?
        } else {
            builds
                .preferred()
                .ok_or_else(|| no_versions(target.loader(), target.game()))?
        };
        Ok(build.coordinate().to_owned())
    })
    .await
}

fn no_versions(loader: LoaderKind, game: &str) -> LoaderError {
    LoaderError::NoVersions {
        loader,
        game_version: game.to_owned(),
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/installation/loader/src/maven_metadata.rs"]
mod tests;
