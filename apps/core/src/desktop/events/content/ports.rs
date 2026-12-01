// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeMap, future::Future};

use axlauncher_spi::{
    curseforge::{self as cf, File, Mod},
    modrinth::{
        CatalogError, HashAlgorithm, Member, Organization, Project, ProjectKey, TeamId,
        UpdateFilters, Version,
    },
};
use axlauncher_worker::modrinth::DesktopModrinth;

use crate::desktop::{
    curseforge::DesktopCurseForge,
    project_images::{ProjectImageError, project_image},
};

pub type ByHash<T> = BTreeMap<String, T>;
pub type FingerprintMatches = BTreeMap<u32, Vec<File>>;

pub trait ModrinthCatalog: Sync {
    fn versions(
        &self,
        hashes: &[String],
    ) -> impl Future<Output = Result<ByHash<Version>, CatalogError>>;
    fn projects(
        &self,
        keys: &[ProjectKey],
    ) -> impl Future<Output = Result<Vec<Project>, CatalogError>>;
    fn teams(&self, ids: &[TeamId])
    -> impl Future<Output = Result<Vec<Vec<Member>>, CatalogError>>;
    fn organizations(
        &self,
        keys: &[ProjectKey],
    ) -> impl Future<Output = Result<Vec<Organization>, CatalogError>>;
    fn updates(
        &self,
        hashes: &[String],
        filters: &UpdateFilters,
    ) -> impl Future<Output = Result<ByHash<Vec<Version>>, CatalogError>>;
}

pub trait CurseForgeCatalog {
    fn configured(&self) -> bool;
    fn fingerprints(
        &self,
        fingerprints: &[u32],
    ) -> impl Future<Output = Result<FingerprintMatches, cf::CatalogError>>;
    fn projects(&self, ids: &[u32]) -> impl Future<Output = Result<Vec<Mod>, cf::CatalogError>>;
    fn files(&self, ids: &[u32]) -> impl Future<Output = Result<Vec<File>, cf::CatalogError>>;
}

pub enum IconError {
    Refused,
    Unavailable,
}

pub trait IconSource: Sync {
    fn icon(&self, url: &str) -> impl Future<Output = Result<Vec<u8>, IconError>>;
}

pub(super) struct ModrinthPort<'a>(pub &'a DesktopModrinth);

impl ModrinthCatalog for ModrinthPort<'_> {
    async fn versions(&self, hashes: &[String]) -> Result<ByHash<Version>, CatalogError> {
        self.0
            .versions_by_hash_batched(HashAlgorithm::Sha1, hashes)
            .await
    }

    async fn projects(&self, keys: &[ProjectKey]) -> Result<Vec<Project>, CatalogError> {
        self.0.get_projects_batched(keys).await
    }

    async fn teams(&self, ids: &[TeamId]) -> Result<Vec<Vec<Member>>, CatalogError> {
        self.0.teams_batched(ids).await
    }

    async fn organizations(&self, keys: &[ProjectKey]) -> Result<Vec<Organization>, CatalogError> {
        self.0.get_organizations_batched(keys).await
    }

    async fn updates(
        &self,
        hashes: &[String],
        filters: &UpdateFilters,
    ) -> Result<ByHash<Vec<Version>>, CatalogError> {
        self.0
            .all_matching_updates_batched(HashAlgorithm::Sha1, hashes, filters)
            .await
    }
}

impl CurseForgeCatalog for DesktopCurseForge {
    fn configured(&self) -> bool {
        self.is_configured()
    }
    async fn fingerprints(
        &self,
        fingerprints: &[u32],
    ) -> Result<FingerprintMatches, cf::CatalogError> {
        self.match_fingerprints(fingerprints).await
    }
    async fn projects(&self, ids: &[u32]) -> Result<Vec<Mod>, cf::CatalogError> {
        self.get_mods(ids).await
    }
    async fn files(&self, ids: &[u32]) -> Result<Vec<File>, cf::CatalogError> {
        self.get_files(ids).await
    }
}

pub(super) struct ProjectImages;

impl IconSource for ProjectImages {
    async fn icon(&self, url: &str) -> Result<Vec<u8>, IconError> {
        match project_image(url.to_owned()).await {
            Ok(bytes) => Ok(bytes),
            Err(error)
                if error.retry_delay().is_none()
                    && !matches!(error, ProjectImageError::Internal(_)) =>
            {
                Err(IconError::Refused)
            }
            Err(_) => Err(IconError::Unavailable),
        }
    }
}
