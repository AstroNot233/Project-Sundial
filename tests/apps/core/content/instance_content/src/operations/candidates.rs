// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Mutex;

use axlauncher_content_index::{Channel, ProjectRecord};
use serde_json::json;

use super::*;
use crate::{
    ProjectSummary, UpdateState,
    ports::{ByHash, FingerprintMatches},
};

const SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";

#[derive(Default)]
struct Catalog {
    modrinth: Mutex<Vec<mr::VersionFilters>>,
    curseforge: Mutex<Vec<cf::FileFilters>>,
}

impl ModrinthCatalog for Catalog {
    async fn project_versions(
        &self,
        key: &mr::ProjectKey,
        filters: &mr::VersionFilters,
    ) -> Result<Vec<mr::Version>, mr::CatalogError> {
        assert_eq!(key.as_str(), "example");
        self.modrinth.lock().unwrap().push(filters.clone());
        Ok(vec![
            version("old", "2026-01-01T00:00:00Z", "1.20.1", true),
            version("other", "2026-01-03T00:00:00Z", "1.21.11", true),
            version("new", "2026-01-02T00:00:00Z", "1.20.1", false),
        ])
    }
    async fn versions_by_id(
        &self,
        _: &[mr::VersionId],
    ) -> Result<Vec<mr::Version>, mr::CatalogError> {
        unreachable!()
    }
    async fn versions(&self, _: &[String]) -> Result<ByHash<mr::Version>, mr::CatalogError> {
        unreachable!()
    }
    async fn projects(&self, _: &[mr::ProjectKey]) -> Result<Vec<mr::Project>, mr::CatalogError> {
        unreachable!()
    }
    async fn teams(&self, _: &[mr::TeamId]) -> Result<Vec<Vec<mr::Member>>, mr::CatalogError> {
        unreachable!()
    }
    async fn organizations(
        &self,
        _: &[mr::ProjectKey],
    ) -> Result<Vec<mr::Organization>, mr::CatalogError> {
        unreachable!()
    }
    async fn updates(
        &self,
        _: &[String],
        _: &mr::UpdateFilters,
    ) -> Result<ByHash<Vec<mr::Version>>, mr::CatalogError> {
        unreachable!()
    }
}

impl CurseForgeCatalog for Catalog {
    async fn project_files(
        &self,
        id: u32,
        filters: &cf::FileFilters,
        request: cf::PageRequest,
    ) -> Result<cf::Page<cf::File>, cf::CatalogError> {
        assert_eq!(id, 5);
        assert_eq!(request, cf::PageRequest::new(0, 50).unwrap());
        self.curseforge.lock().unwrap().push(filters.clone());
        let data = vec![
            json!({"id": 9, "modId": 5, "gameId": 432, "displayName": "New", "fileName": "new.jar", "fileLength": 3, "isAvailable": true, "gameVersions": ["1.20.1"], "fileDate": "2026-01-02T00:00:00Z", "releaseType": 1}),
            json!({"id": 8, "modId": 5, "gameId": 432, "displayName": "Old", "fileName": "old.jar", "fileLength": 3, "isAvailable": true, "gameVersions": ["1.21.11"], "fileDate": "2026-01-01T00:00:00Z", "releaseType": 1, "hashes": [{"algo": 1, "value": SHA1}]}),
        ];
        Ok(serde_json::from_value(json!({"data": data, "pagination": {"index": 0, "pageSize": 50, "resultCount": 2, "totalCount": 2}})).unwrap())
    }
    fn configured(&self) -> bool {
        true
    }
    async fn fingerprints(&self, _: &[u32]) -> Result<FingerprintMatches, cf::CatalogError> {
        unreachable!()
    }
    async fn projects(&self, _: &[u32]) -> Result<Vec<cf::Mod>, cf::CatalogError> {
        unreachable!()
    }
    async fn files(&self, _: &[u32]) -> Result<Vec<cf::File>, cf::CatalogError> {
        unreachable!()
    }
}

fn version(id: &str, published: &str, game: &str, digest: bool) -> mr::Version {
    serde_json::from_value(json!({
        "id": id, "project_id": "example", "name": id, "version_number": id,
        "version_type": "release", "date_published": published, "game_versions": [game],
        "loaders": ["fabric"], "files": [{"filename": "mod.jar", "size": 3, "primary": false,
            "url": "https://cdn.modrinth.com/data/example/versions/file/mod.jar",
            "hashes": {"sha1": digest.then_some(SHA1)}}]
    }))
    .unwrap()
}

fn entry(platform: Platform, id: &str) -> ContentEntry {
    let project = ProjectRecord {
        reference: ProjectRef::new(platform, id),
        slug: "example".into(),
        name: "Example".into(),
        authors: vec![],
        icon_url: None,
        latest: None,
    };
    let mut entry = ContentEntry::local("mods/mod.jar", 3, None, true, UpdateState::Unchecked);
    entry.project = Some(ProjectSummary::from(&project));
    entry
}

#[tokio::test]
async fn modrinth_filters_sorts_and_marks_installed_and_manual_versions() {
    let catalog = Catalog::default();
    let mut entry = entry(Platform::Modrinth, "example");
    let installed =
        modrinth::version(version("old", "2026-01-01T00:00:00Z", "1.20.1", true)).unwrap();
    entry.version = Some(VersionSummary::from(&installed));
    let target = Target::new(vec!["fabric".into()], "1.20.1".into(), Channel::Release);
    let compatible = candidates(
        Some(&catalog),
        &catalog,
        &entry,
        &[],
        Some(&target),
        CandidateScope::Compatible,
    )
    .await
    .unwrap();
    assert_eq!(
        compatible
            .iter()
            .map(|item| item.version.label.as_str())
            .collect::<Vec<_>>(),
        ["new", "old"]
    );
    assert!(compatible[0].download.is_none());
    assert!(compatible[1].installed && compatible[1].download.is_some());
    let all = candidates(
        Some(&catalog),
        &catalog,
        &entry,
        &[],
        Some(&target),
        CandidateScope::All,
    )
    .await
    .unwrap();
    assert_eq!(all[0].version.label, "other");
    assert!(!all[0].compatible);
    let filters = catalog.modrinth.into_inner().unwrap();
    assert_eq!(filters[0].loaders, ["fabric"]);
    assert_eq!(filters[0].game_versions, ["1.20.1"]);
    assert!(filters[1].loaders.is_empty() && filters[1].game_versions.is_empty());
}

#[tokio::test]
async fn curseforge_merges_loader_results_and_checks_the_target_game() {
    let catalog = Catalog::default();
    let entry = entry(Platform::CurseForge, "5");
    let target = Target::new(
        vec!["forge".into(), "neoforge".into()],
        "1.20.1".into(),
        Channel::Release,
    );
    let all = candidates(
        None::<&Catalog>,
        &catalog,
        &entry,
        &[],
        Some(&target),
        CandidateScope::All,
    )
    .await
    .unwrap();
    assert_eq!(all.len(), 2);
    assert!(all[0].compatible && all[0].download.is_none());
    assert!(!all[1].compatible && all[1].download.is_some());
    let compatible = candidates(
        None::<&Catalog>,
        &catalog,
        &entry,
        &[],
        Some(&target),
        CandidateScope::Compatible,
    )
    .await
    .unwrap();
    assert_eq!(compatible.len(), 1);
    let filters = catalog.curseforge.into_inner().unwrap();
    assert_eq!(filters[0].loader, Some(cf::ModLoaderType::Forge));
    assert_eq!(filters[1].loader, Some(cf::ModLoaderType::NeoForge));
    assert!(filters[0].game_version.is_none());
    assert_eq!(filters[2].game_version.as_deref(), Some("1.20.1"));
}

#[test]
fn modrinth_selects_an_explicit_primary_or_the_only_published_file() {
    let mut published = version("example", "2026-01-01T00:00:00Z", "1.20.1", true);
    assert_eq!(primary_file(&published).unwrap().filename, "mod.jar");
    let mut file = version("other", "2026-01-01T00:00:00Z", "1.20.1", true)
        .files
        .remove(0);
    file.filename = "primary.jar".into();
    published.files.push(file);
    assert!(primary_file(&published).is_none());
    published.files[1].primary = true;
    assert_eq!(primary_file(&published).unwrap().filename, "primary.jar");
}
