// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Forge: a Maven catalog for browsing and promotions for the default build.
//!
//! Forge publishes two loader versions per game version, `latest` and
//! `recommended`, in one small JSON document. Everything else about an install
//! comes from an installer jar downloaded by the installation system. The
//! Maven catalog also lists builds without a
//! promotion, including historical builds.

use std::collections::BTreeMap;
use std::time::Duration;

use axlauncher_mc_version::MavenTarget;
use axlauncher_network_spi::{FetchError, FetchKind, Network};
use axlauncher_spi::{
    LoaderError, LoaderInstaller, LoaderKind, LoaderProfile, LoaderRequest, LoaderResolution,
    LoaderVersion, ModLoader,
};
use serde::Deserialize;

use crate::{installer, maven_metadata};

/// Where Forge lists the versions it recommends.
const PROMOTIONS: &str =
    "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json";

/// Limit how long optional recommendations can hold up the Maven listing.
const CATALOG_PROMOTIONS_TIMEOUT: Duration = Duration::from_secs(3);

/// The channels a promotion entry can name.
const RECOMMENDED: &str = "recommended";
const LATEST: &str = "latest";

#[derive(Deserialize)]
struct Promotions {
    promos: BTreeMap<String, String>,
}

impl Promotions {
    fn version(&self, game_version: &str, channel: &str) -> Option<&str> {
        self.promos
            .get(&format!("{game_version}-{channel}"))
            .map(String::as_str)
    }
}

/// Forge's published loader versions.
#[derive(Debug, Clone)]
pub struct ForgeApi<N: Network> {
    network: N,
}

impl<N: Network> ForgeApi<N> {
    pub fn new(network: N) -> Self {
        Self { network }
    }
}

impl<N: Network> ModLoader for ForgeApi<N> {
    fn kind(&self) -> LoaderKind {
        LoaderKind::Forge
    }

    async fn versions(&self, game_version: &str) -> Result<Vec<LoaderVersion>, LoaderError> {
        let target = maven_metadata::target(self.kind(), game_version)?;
        let (builds, recommended) = tokio::join!(
            maven_metadata::fetch_builds(&self.network, &target, Ok),
            tokio::time::timeout(
                CATALOG_PROMOTIONS_TIMEOUT,
                self.promoted_version(game_version, &[RECOMMENDED]),
            ),
        );
        let mut versions = builds?.into_offers();
        if let Ok(Ok(recommended)) = recommended
            && let Some(entry) = versions
                .iter_mut()
                .find(|entry| entry.version == recommended)
        {
            entry.stable = Some(true);
        }
        Ok(versions)
    }

    async fn resolve(&self, request: LoaderRequest) -> Result<LoaderResolution, LoaderError> {
        let target = maven_metadata::target(self.kind(), &request.game_version)?;
        let installer = if let Some(requested) = request.loader_version.as_deref() {
            self.pinned(&target, requested).await?
        } else {
            let coordinate = self.default_coordinate(&target).await?;
            self.candidate(&target, &coordinate).await?
        };
        Ok(LoaderResolution::Installer(installer))
    }

    fn installer_profile(
        &self,
        bytes: &[u8],
        game_version: &str,
    ) -> Result<LoaderProfile, LoaderError> {
        installer::parse(self.kind(), bytes, game_version)
    }
}

impl<N: Network> ForgeApi<N> {
    async fn promoted_version(
        &self,
        game_version: &str,
        channels: &[&str],
    ) -> Result<String, LoaderError> {
        self.network
            .fetch_with(PROMOTIONS, FetchKind::UnverifiedMetadata, |response| {
                promoted_version(game_version, channels, response)
            })
            .await
    }

    async fn default_coordinate(&self, target: &MavenTarget<'_>) -> Result<String, LoaderError> {
        let promotion = match self
            .promoted_version(target.game(), &[RECOMMENDED, LATEST])
            .await
        {
            Ok(promotion) => Some(promotion),
            Err(LoaderError::NoVersions { .. }) => None,
            Err(error) => return Err(error),
        };
        maven_metadata::fetch_builds(&self.network, target, |builds| {
            promotion
                .as_deref()
                .and_then(|version| builds.find(version))
                .or_else(|| builds.preferred())
                .map(|build| build.coordinate().to_owned())
                .ok_or_else(|| no_versions(target.game()))
        })
        .await
    }

    async fn pinned(
        &self,
        target: &MavenTarget<'_>,
        requested: &str,
    ) -> Result<LoaderInstaller, LoaderError> {
        let candidate = self.candidate(target, requested).await?;
        if candidate.sha1.is_some() {
            return Ok(candidate);
        }
        match maven_metadata::resolve(&self.network, target, Some(requested)).await {
            Ok(coordinate) => maven_metadata::locate(&self.network, target, &coordinate).await,
            Err(LoaderError::Unavailable { .. } | LoaderError::Malformed { .. }) => Ok(candidate),
            Err(error) => Err(error),
        }
    }

    async fn candidate(
        &self,
        target: &MavenTarget<'_>,
        requested: &str,
    ) -> Result<LoaderInstaller, LoaderError> {
        let (primary, alternate) =
            target
                .forge_coordinates(requested)
                .ok_or_else(|| LoaderError::UnknownVersion {
                    loader: self.kind(),
                    version: requested.to_owned(),
                })?;
        let primary = maven_metadata::locate(&self.network, target, &primary).await?;
        let Some(alternate) = alternate.filter(|_| primary.sha1.is_none()) else {
            return Ok(primary);
        };
        let alternate = maven_metadata::locate(&self.network, target, &alternate).await?;
        Ok(if alternate.sha1.is_some() {
            alternate
        } else {
            primary
        })
    }
}

fn promoted_version(
    game_version: &str,
    channels: &[&str],
    response: Result<Vec<u8>, FetchError>,
) -> Result<String, LoaderError> {
    let loader = LoaderKind::Forge;
    let bytes = response.map_err(|source| LoaderError::Unavailable { loader, source })?;
    let promotions: Promotions =
        serde_json::from_slice(&bytes).map_err(|error| LoaderError::Malformed {
            loader,
            reason: format!("a promotions list that does not parse: {error}"),
        })?;
    channels
        .iter()
        .find_map(|channel| promotions.version(game_version, channel))
        .map(str::to_owned)
        .ok_or_else(|| no_versions(game_version))
}

fn no_versions(game_version: &str) -> LoaderError {
    LoaderError::NoVersions {
        loader: LoaderKind::Forge,
        game_version: game_version.to_owned(),
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/core/loader/src/forge.rs"]
mod tests;
