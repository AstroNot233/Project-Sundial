// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Resolving a mod loader into a version profile or installer archive.
//!
//! A loader's metadata service publishes two things a launcher needs: the
//! loader versions it offers for a game version, and a version profile — a
//! document that names the vanilla version in `inheritsFrom` and adds the
//! loader's main class, libraries and arguments. Forge and NeoForge keep the
//! profile in an archive that the installation system downloads. Pinned
//! versions can resolve directly from the profile or installer checksum.
//!
//! [`provider`] selects a [`ModLoader`] for both catalog requests and installs.
//! Loaders with different formats keep their parsing and resolution separate.

use axlauncher_mc_version::is_path_safe_version;
use axlauncher_network_spi::{FetchError, FetchKind, Network};
use axlauncher_spi::{
    LoaderError, LoaderKind, LoaderProfile, LoaderRequest, LoaderResolution, LoaderVersion,
    ModLoader,
};
use serde::Deserialize;

mod forge;
mod installer;
mod library;
mod maven_metadata;
mod neoforge;
mod providers;
pub use providers::{installer_candidates, provider, supported_kinds};

const BAD_REQUEST: u16 = 400;
const NOT_FOUND: u16 = 404;

/// Fabric's metadata service, whose scheme the `/versions/...` paths below are
/// written for.
const FABRIC_META: &str = "https://meta.fabricmc.net/v2";

/// Legacy Fabric's separate catalog for older Minecraft releases.
const LEGACY_FABRIC_META: &str = "https://meta.legacyfabric.net/v2";

/// Quilt's metadata service, whose scheme matches Fabric's.
const QUILT_META: &str = "https://meta.quiltmc.org/v3";

/// A loader whose metadata service publishes versions and version profiles.
///
/// The network provider is owned rather than borrowed so the type can be held
/// in the wiring for as long as the launcher runs, which is where a provider
/// is chosen once.
#[derive(Debug, Clone)]
struct LoaderApi<N: Network> {
    network: N,
    kind: LoaderKind,
    base: &'static str,
}

impl<N: Network> LoaderApi<N> {
    /// Fabric's metadata at its public service.
    pub fn fabric(network: N) -> Self {
        Self {
            network,
            kind: LoaderKind::Fabric,
            base: FABRIC_META,
        }
    }

    /// Legacy Fabric's Minecraft versions and launch profiles.
    pub fn legacy_fabric(network: N) -> Self {
        Self {
            network,
            kind: LoaderKind::LegacyFabric,
            base: LEGACY_FABRIC_META,
        }
    }

    /// Quilt's metadata at its public service.
    pub fn quilt(network: N) -> Self {
        Self {
            network,
            kind: LoaderKind::Quilt,
            base: QUILT_META,
        }
    }

    fn versions_url(&self, game_version: &str) -> String {
        format!("{}/versions/loader/{game_version}", self.base)
    }

    fn profile_url(&self, game_version: &str, loader_version: &str) -> String {
        format!(
            "{}/versions/loader/{game_version}/{loader_version}/profile/json",
            self.base
        )
    }

    fn parse_versions(
        &self,
        game_version: &str,
        response: Result<Vec<u8>, FetchError>,
    ) -> Result<Vec<LoaderVersion>, LoaderError> {
        let no_versions = || LoaderError::NoVersions {
            loader: self.kind,
            game_version: game_version.into(),
        };
        let bytes = match response {
            Ok(bytes) => bytes,
            // Fabric sends a 400 with an empty list for unsupported versions.
            Err(FetchError::Rejected { body, .. }) if is_empty_listing(&body) => {
                return Err(no_versions());
            }
            Err(source) => {
                return Err(LoaderError::Unavailable {
                    loader: self.kind,
                    source,
                });
            }
        };
        let entries: Vec<Entry> =
            serde_json::from_slice(&bytes).map_err(|error| LoaderError::Malformed {
                loader: self.kind,
                reason: format!("a listing that does not parse: {error}"),
            })?;
        if entries.is_empty() {
            return Err(no_versions());
        }
        Ok(entries
            .into_iter()
            .map(|entry| LoaderVersion {
                version: entry.loader.version,
                stable: entry.loader.stable,
            })
            .collect())
    }

    async fn recommended_version(&self, game: &str) -> Result<String, LoaderError> {
        let offers = self.versions(game).await?;
        Ok(recommended(&offers).version.clone())
    }

    fn unknown_version(&self, version: &str) -> LoaderError {
        LoaderError::UnknownVersion {
            loader: self.kind,
            version: version.to_owned(),
        }
    }

    fn parse_profile(
        &self,
        game_version: &str,
        chosen: &str,
        response: Result<Vec<u8>, FetchError>,
    ) -> Result<(ProfileHead, Vec<u8>), LoaderError> {
        let bytes = match response {
            Ok(bytes) => bytes,
            Err(FetchError::Rejected {
                status: BAD_REQUEST | NOT_FOUND,
                ..
            }) => return Err(self.unknown_version(chosen)),
            Err(source) => {
                return Err(LoaderError::Unavailable {
                    loader: self.kind,
                    source,
                });
            }
        };
        let head: ProfileHead =
            serde_json::from_slice(&bytes).map_err(|error| LoaderError::Malformed {
                loader: self.kind,
                reason: format!("a profile that does not parse: {error}"),
            })?;
        if head.id.trim().is_empty() {
            return Err(LoaderError::Malformed {
                loader: self.kind,
                reason: "a profile without an id".into(),
            });
        }
        if head.inherits_from.as_deref() != Some(game_version) {
            return Err(LoaderError::Malformed {
                loader: self.kind,
                reason: format!(
                    "a profile for {} that does not extend it",
                    head.inherits_from.as_deref().unwrap_or("nothing")
                ),
            });
        }
        Ok((head, bytes))
    }
}

/// One listing entry, as both services write it.
#[derive(Deserialize)]
struct Entry {
    loader: Tag,
}

#[derive(Deserialize)]
struct Tag {
    version: String,
    #[serde(default)]
    stable: Option<bool>,
}

/// The part of a version profile this provider must understand: its id, and
/// the vanilla version it extends.
#[derive(Deserialize)]
struct ProfileHead {
    id: String,
    #[serde(rename = "inheritsFrom")]
    inherits_from: Option<String>,
}

impl<N: Network> ModLoader for LoaderApi<N> {
    fn kind(&self) -> LoaderKind {
        self.kind
    }

    async fn versions(&self, game_version: &str) -> Result<Vec<LoaderVersion>, LoaderError> {
        let url = self.versions_url(game_version);
        self.network
            .fetch_with(&url, FetchKind::UnverifiedMetadata, |response| {
                self.parse_versions(game_version, response)
            })
            .await
    }

    async fn resolve(&self, request: LoaderRequest) -> Result<LoaderResolution, LoaderError> {
        let chosen = match request.loader_version {
            Some(version) if is_path_safe_version(&version) => version,
            Some(version) => return Err(self.unknown_version(&version)),
            None => self.recommended_version(&request.game_version).await?,
        };

        let url = self.profile_url(&request.game_version, &chosen);
        let (head, bytes) = self
            .network
            .fetch_with(&url, FetchKind::UnverifiedMetadata, |response| {
                self.parse_profile(&request.game_version, &chosen, response)
            })
            .await?;

        let (version_id, document) = if self.kind == LoaderKind::LegacyFabric {
            finalize_legacy_fabric_profile(self.kind, &head.id, bytes)?
        } else {
            (format!("{}-{chosen}", request.game_version), bytes)
        };
        Ok(LoaderResolution::Profile(LoaderProfile {
            installer_recipe: None,
            version_id,
            document,
            files: Vec::new(),
        }))
    }

    fn installer_profile(&self, _: &[u8], _: &str) -> Result<LoaderProfile, LoaderError> {
        Err(LoaderError::Unsupported {
            loader: self.kind(),
        })
    }
}

/// The version to use when a caller does not name one: the newest stable entry
/// if there is one, otherwise the newest entry.
///
/// The services list newest first, so this is the first match in listing order
/// rather than a version comparison: a loader's scheme is its own, and parsing
/// it here would break on the first beta that spells itself differently.
fn recommended(offers: &[LoaderVersion]) -> &LoaderVersion {
    offers
        .iter()
        .find(|offer| offer.stable == Some(true))
        .unwrap_or(&offers[0])
}

/// Whether a rejected body is an empty JSON list.
fn is_empty_listing(body: &[u8]) -> bool {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) else {
        return false;
    };
    value.as_array().is_some_and(|entries| entries.is_empty())
}

#[axlauncher_attributes::compat(
    reason = "Legacy Fabric profiles reuse Fabric's fabric-loader-* version ID prefix and omit downloads.classifiers on legacy natives entries",
    remove_when = "Legacy Fabric support is dropped or upstream profiles emit distinct IDs and explicit classifier downloads"
)]
fn finalize_legacy_fabric_profile(
    kind: LoaderKind,
    head_id: &str,
    bytes: Vec<u8>,
) -> Result<(String, Vec<u8>), LoaderError> {
    Ok((
        format!("legacy-{head_id}"),
        library::fill_native_classifiers(kind, bytes)?,
    ))
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/installation/loader/src/lib.rs"]
mod tests;
