// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeMap, future::Future};

use axlauncher_spi::{
    curseforge::{self as cf, File, FileFilters, Mod, Page, PageRequest},
    modrinth::{
        CatalogError, Member, Organization, Project, ProjectKey, TeamId, UpdateFilters, Version,
        VersionFilters, VersionId,
    },
};

pub type ByHash<T> = BTreeMap<String, T>;
pub type FingerprintMatches = BTreeMap<u32, Vec<File>>;

pub trait ModrinthCatalog: Sync {
    fn project_versions(
        &self,
        project: &ProjectKey,
        filters: &VersionFilters,
    ) -> impl Future<Output = Result<Vec<Version>, CatalogError>>;
    fn versions_by_id(
        &self,
        ids: &[VersionId],
    ) -> impl Future<Output = Result<Vec<Version>, CatalogError>>;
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
    fn project_files(
        &self,
        mod_id: u32,
        filters: &FileFilters,
        page: PageRequest,
    ) -> impl Future<Output = Result<Page<File>, cf::CatalogError>>;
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
