// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_network_spi::Network;
use axlauncher_spi::{
    LoaderError, LoaderInstaller, LoaderKind, LoaderProfile, LoaderRequest, LoaderResolution,
    LoaderVersion, ModLoader,
};

use crate::{LoaderApi, forge::ForgeApi, maven_metadata, neoforge::NeoForgeApi};

/// Local Maven installer names for a pinned loader build, in lookup order.
pub fn installer_candidates(kind: LoaderKind, game: &str, build: &str) -> Vec<LoaderInstaller> {
    let Ok(target) = maven_metadata::target(kind, game) else {
        return Vec::new();
    };
    let coordinates = match kind {
        LoaderKind::Forge => {
            let Some((primary, alternate)) = target.forge_coordinates(build) else {
                return Vec::new();
            };
            [Some(primary), alternate]
        }
        LoaderKind::NeoForge => [target.neoforge_coordinate(build), None],
        _ => return Vec::new(),
    };
    coordinates
        .into_iter()
        .flatten()
        .filter_map(|coordinate| maven_metadata::installer(&target, &coordinate).ok())
        .collect()
}

/// The loader kinds with a backend in this build, in picker order.
pub fn supported_kinds() -> impl Iterator<Item = LoaderKind> {
    LoaderKind::ALL
        .into_iter()
        .filter(|kind| *kind != LoaderKind::OptiFine)
}

/// One provider for both catalog lookup and installation.
pub fn provider<N: Network>(network: N, kind: LoaderKind) -> Result<impl ModLoader, LoaderError> {
    let provider = match kind {
        LoaderKind::Fabric => Provider::Metadata(LoaderApi::fabric(network)),
        LoaderKind::LegacyFabric => Provider::Metadata(LoaderApi::legacy_fabric(network)),
        LoaderKind::Quilt => Provider::Metadata(LoaderApi::quilt(network)),
        LoaderKind::Forge => Provider::Forge(ForgeApi::new(network)),
        LoaderKind::NeoForge => Provider::NeoForge(NeoForgeApi::new(network)),
        LoaderKind::OptiFine => return Err(LoaderError::Unsupported { loader: kind }),
    };
    Ok(provider)
}

enum Provider<N: Network> {
    Metadata(LoaderApi<N>),
    Forge(ForgeApi<N>),
    NeoForge(NeoForgeApi<N>),
}

impl<N: Network> ModLoader for Provider<N> {
    fn kind(&self) -> LoaderKind {
        match self {
            Self::Metadata(api) => api.kind(),
            Self::Forge(api) => api.kind(),
            Self::NeoForge(api) => api.kind(),
        }
    }

    async fn versions(&self, game_version: &str) -> Result<Vec<LoaderVersion>, LoaderError> {
        match self {
            Self::Metadata(api) => api.versions(game_version).await,
            Self::Forge(api) => api.versions(game_version).await,
            Self::NeoForge(api) => api.versions(game_version).await,
        }
    }

    async fn resolve(&self, request: LoaderRequest) -> Result<LoaderResolution, LoaderError> {
        match self {
            Self::Metadata(api) => api.resolve(request).await,
            Self::Forge(api) => api.resolve(request).await,
            Self::NeoForge(api) => api.resolve(request).await,
        }
    }

    fn installer_profile(
        &self,
        bytes: &[u8],
        game_version: &str,
    ) -> Result<LoaderProfile, LoaderError> {
        match self {
            Self::Metadata(api) => api.installer_profile(bytes, game_version),
            Self::Forge(api) => api.installer_profile(bytes, game_version),
            Self::NeoForge(api) => api.installer_profile(bytes, game_version),
        }
    }
}
