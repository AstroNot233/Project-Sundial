// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! NeoForge: a Maven metadata document and an installer jar.
//!
//! Minecraft version conventions select the repository and interpret its
//! listing. The provider locates the installer and parses the downloaded archive.

use axlauncher_network_spi::Network;
use axlauncher_spi::{
    LoaderError, LoaderKind, LoaderProfile, LoaderRequest, LoaderResolution, LoaderVersion,
    ModLoader,
};

use crate::{installer, maven_metadata};

/// NeoForge's published loader versions.
#[derive(Debug, Clone)]
pub struct NeoForgeApi<N: Network> {
    network: N,
}

impl<N: Network> NeoForgeApi<N> {
    pub fn new(network: N) -> Self {
        Self { network }
    }
}

impl<N: Network> ModLoader for NeoForgeApi<N> {
    fn kind(&self) -> LoaderKind {
        LoaderKind::NeoForge
    }

    async fn versions(&self, game_version: &str) -> Result<Vec<LoaderVersion>, LoaderError> {
        let target = maven_metadata::target(self.kind(), game_version)?;
        maven_metadata::fetch_builds(&self.network, &target, |builds| Ok(builds.into_offers()))
            .await
    }

    async fn resolve(&self, request: LoaderRequest) -> Result<LoaderResolution, LoaderError> {
        let target = maven_metadata::target(self.kind(), &request.game_version)?;
        if let Some(coordinate) = request
            .loader_version
            .as_deref()
            .and_then(|version| target.neoforge_coordinate(version))
            && let installer = maven_metadata::locate(&self.network, &target, &coordinate).await?
            && installer.sha1.is_some()
        {
            return Ok(LoaderResolution::Installer {
                primary: installer,
                alternate: None,
            });
        }
        let coordinate =
            maven_metadata::resolve(&self.network, &target, request.loader_version.as_deref())
                .await?;
        maven_metadata::locate(&self.network, &target, &coordinate)
            .await
            .map(|primary| LoaderResolution::Installer {
                primary,
                alternate: None,
            })
    }

    fn installer_profile(
        &self,
        bytes: &[u8],
        game_version: &str,
    ) -> Result<LoaderProfile, LoaderError> {
        installer::parse(self.kind(), bytes, game_version)
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/installation/loader/src/neoforge.rs"]
mod tests;
