// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;

use axlauncher_spi::modrinth::{
    CatalogError, HashAlgorithm, Member, Organization, Project, ProjectKey, TeamId, UpdateFilters,
    Version,
};
use axlauncher_worker::modrinth::DesktopModrinth;

pub(super) type ByHash<T> = BTreeMap<String, T>;

pub(super) trait RemoteCatalog: Sync {
    async fn versions(&self, hashes: &[String]) -> Result<ByHash<Version>, CatalogError>;
    async fn projects(&self, keys: &[ProjectKey]) -> Result<Vec<Project>, CatalogError>;
    async fn teams(&self, ids: &[TeamId]) -> Result<Vec<Vec<Member>>, CatalogError>;
    async fn organizations(&self, keys: &[ProjectKey]) -> Result<Vec<Organization>, CatalogError>;
    async fn updates(
        &self,
        hashes: &[String],
        filters: &UpdateFilters,
    ) -> Result<ByHash<Vec<Version>>, CatalogError>;
}

impl RemoteCatalog for DesktopModrinth {
    async fn versions(&self, hashes: &[String]) -> Result<ByHash<Version>, CatalogError> {
        self.versions_by_hash_batched(HashAlgorithm::Sha1, hashes)
            .await
    }

    async fn projects(&self, keys: &[ProjectKey]) -> Result<Vec<Project>, CatalogError> {
        self.get_projects_batched(keys).await
    }

    async fn teams(&self, ids: &[TeamId]) -> Result<Vec<Vec<Member>>, CatalogError> {
        self.teams_batched(ids).await
    }

    async fn organizations(&self, keys: &[ProjectKey]) -> Result<Vec<Organization>, CatalogError> {
        self.get_organizations_batched(keys).await
    }

    async fn updates(
        &self,
        hashes: &[String],
        filters: &UpdateFilters,
    ) -> Result<ByHash<Vec<Version>>, CatalogError> {
        self.all_matching_updates_batched(HashAlgorithm::Sha1, hashes, filters)
            .await
    }
}
