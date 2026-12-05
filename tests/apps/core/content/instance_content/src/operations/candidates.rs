// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::VersionRef;
use std::sync::Mutex;

use axlauncher_content_index::{
    Channel, ContentIndex, Dependency, DependencyKind, Lookup, Sha1, VersionRecord,
};
use axlauncher_storage::DataDir;
use serde_json::json;

use super::*;
use crate::{
    modrinth,
    operations::primary_file,
    ports::{ByHash, FingerprintMatches},
};

const SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";

#[path = "candidates/planning.rs"]
mod planning;

#[derive(Default)]
struct Catalog {
    modrinth: Mutex<Vec<mr::VersionFilters>>,
    curseforge: Mutex<Vec<cf::FileFilters>>,
    offsets: Mutex<Vec<u32>>,
    paged: bool,
    modrinth_paged: bool,
}

impl ModrinthCatalog for Catalog {
    async fn project_versions(
        &self,
        key: &mr::ProjectKey,
        filters: &mr::VersionFilters,
    ) -> Result<Vec<mr::Version>, mr::CatalogError> {
        assert_eq!(key.as_str(), "example");
        self.modrinth.lock().unwrap().push(filters.clone());
        if self.modrinth_paged {
            return Ok(modrinth_page(filters));
        }
        let mut beta = version("beta", "2026-01-01T00:00:00Z", "1.20.1", true);
        beta.version_type = mr::VersionType::Beta;
        Ok(vec![
            version("old", "2026-01-01T00:00:00Z", "1.20.1", true),
            version("other", "2026-01-03T00:00:00Z", "1.21.11", true),
            version("new", "2026-01-02T00:00:00Z", "1.20.1", false),
            beta,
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
        self.curseforge.lock().unwrap().push(filters.clone());
        self.offsets.lock().unwrap().push(request.index());
        if self.paged {
            return fake_page(request, filters.game_version.as_deref().unwrap());
        }
        assert_eq!(request, cf::PageRequest::new(0, 50).unwrap());
        let mut data = vec![
            json!({"id": 9, "modId": 5, "gameId": 432, "displayName": "New", "fileName": "new.jar", "fileLength": 3, "isAvailable": true, "gameVersions": ["1.20.1", "Forge", "NeoForge"], "fileDate": "2026-01-02T00:00:00Z", "releaseType": 1}),
            json!({"id": 8, "modId": 5, "gameId": 432, "displayName": "Old", "fileName": "old.jar", "fileLength": 3, "isAvailable": true, "gameVersions": ["1.21.11", "Forge"], "fileDate": "2026-01-01T00:00:00Z", "releaseType": 1, "hashes": [{"algo": 1, "value": SHA1}]}),
            json!({"id": 7, "modId": 5, "gameId": 432, "displayName": "Beta", "fileName": "beta.jar", "fileLength": 3, "isAvailable": true, "gameVersions": ["1.20.1", "Forge"], "fileDate": "2025-12-31T00:00:00Z", "releaseType": 2}),
        ];
        if filters.loader.is_none() {
            data.push(json!({"id": 6, "modId": 5, "gameId": 432, "displayName": "Fabric", "fileName": "fabric.jar", "fileLength": 3, "isAvailable": true, "gameVersions": ["1.20.1", "Fabric"], "fileDate": "2025-12-30T00:00:00Z", "releaseType": 1}));
        }
        Ok(serde_json::from_value(json!({"data": data, "pagination": {"index": 0, "pageSize": 50, "resultCount": data.len(), "totalCount": data.len()}})).unwrap())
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

fn modrinth_page(filters: &mr::VersionFilters) -> Vec<mr::Version> {
    (filters.offset.unwrap()..113)
        .take(usize::from(filters.limit.unwrap()))
        .map(|id| {
            version(
                &format!("version{id}"),
                "2026-01-01T00:00:00Z",
                "1.20.1",
                true,
            )
        })
        .collect()
}

fn selection(platform: Platform, project: &str, installed: &str) -> VersionSelection {
    let root = tempfile::tempdir().unwrap();
    let index = ContentIndex::new(&DataDir::isolated(root.path()).unwrap());
    let record = VersionRecord {
        reference: VersionRef::new(platform, installed),
        project: ProjectRef::new(platform, project),
        ..modrinth::version(version("old", "2026-01-01T00:00:00Z", "1.20.1", true)).unwrap()
    };
    let sha1: Sha1 = SHA1.parse().unwrap();
    let lookup = Lookup {
        sha1: sha1.clone(),
        platform,
        version: Some(record.reference.clone()),
    };
    index
        .session()
        .unwrap()
        .store(&[record], &[], &[lookup], &[])
        .unwrap();
    let path = "mods/mod.jar";
    VersionSelection::read(&index, path, [(path, Some(&sha1), true)]).unwrap()
}

#[test]
fn candidate_checks_use_cached_installed_identity_and_only_enabled_projects() {
    let root = tempfile::tempdir().unwrap();
    let index = ContentIndex::new(&DataDir::isolated(root.path()).unwrap());
    let selected =
        modrinth::version(version("old", "2026-01-01T00:00:00Z", "1.20.1", true)).unwrap();
    let mut dependency = selected.clone();
    dependency.reference = VersionRef::new(Platform::Modrinth, "depversion");
    dependency.project = ProjectRef::new(Platform::Modrinth, "dependency");
    let selected_hash: Sha1 = SHA1.parse().unwrap();
    let enabled_hash: Sha1 = "b".repeat(40).parse().unwrap();
    let lookups =
        [(&selected, &selected_hash), (&dependency, &enabled_hash)].map(|(record, sha1)| Lookup {
            sha1: sha1.clone(),
            platform: Platform::Modrinth,
            version: Some(record.reference.clone()),
        });
    let required =
        [selected.project.clone(), dependency.project.clone()].map(|project| Dependency {
            project: Some(project),
            version: None,
            kind: DependencyKind::Required,
        });
    index
        .session()
        .unwrap()
        .store(&[selected.clone(), dependency], &[], &lookups, &[])
        .unwrap();
    let selection = VersionSelection::read(
        &index,
        "mods/selected.jar.disabled",
        [
            ("mods/selected.jar.disabled", Some(&selected_hash), false),
            ("mods/dependency.jar", Some(&enabled_hash), true),
        ],
    )
    .unwrap();
    let expected = selected.project.clone();
    let candidate = Published {
        version: PublishedVersion {
            record: VersionRecord {
                dependencies: required.into(),
                ..selected
            },
            file_name: "mod.jar".into(),
            download: None,
        },
        compatible: true,
    }
    .describe(&selection);
    assert!(candidate.installed);
    assert_eq!(candidate.missing_required, [expected]);
}

#[tokio::test]
async fn modrinth_filters_sorts_and_marks_installed_and_manual_versions() {
    let catalog = Catalog::default();
    let selection = selection(Platform::Modrinth, "example", "old");
    let target = Target::new(vec!["fabric".into()], "1.20.1".into(), Channel::Release);
    let compatible = candidates(
        Some(&catalog),
        &catalog,
        &selection,
        Some(&target),
        first(CandidateScope::Compatible),
    )
    .await
    .unwrap()
    .items;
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
        &selection,
        Some(&target),
        first(CandidateScope::All),
    )
    .await
    .unwrap()
    .items;
    assert_eq!(all[0].version.label, "other");
    assert!(!all[0].compatible);
    assert!(
        all.iter()
            .any(|item| item.version.label == "beta" && !item.compatible)
    );
    let filters = catalog.modrinth.into_inner().unwrap();
    assert_eq!(filters[0].loaders, ["fabric"]);
    assert_eq!(filters[0].game_versions, ["1.20.1"]);
    assert!(matches!(
        filters[0].version_type,
        Some(mr::VersionType::Release)
    ));
    assert!(filters[1].loaders.is_empty() && filters[1].game_versions.is_empty());
}

#[tokio::test]
async fn curseforge_merges_loader_results_and_checks_the_target_game() {
    let catalog = Catalog::default();
    let selection = selection(Platform::CurseForge, "5", "8");
    let target = Target::new(
        vec!["forge".into(), "neoforge".into()],
        "1.20.1".into(),
        Channel::Release,
    );
    let all = candidates(
        None::<&Catalog>,
        &catalog,
        &selection,
        Some(&target),
        first(CandidateScope::All),
    )
    .await
    .unwrap()
    .items;
    assert_eq!(all.len(), 4);
    assert!(all[0].compatible && all[0].download.is_none());
    assert!(!all[1].compatible && all[1].download.is_some());
    assert!(!all[2].compatible && !all[3].compatible);
    assert_eq!(all[3].version.label, "Fabric");
    let compatible = candidates(
        None::<&Catalog>,
        &catalog,
        &selection,
        Some(&target),
        first(CandidateScope::Compatible),
    )
    .await
    .unwrap()
    .items;
    assert_eq!(compatible.len(), 1);
    let filters = catalog.curseforge.into_inner().unwrap();
    assert!(filters[0].loader.is_none() && filters[0].game_version.is_none());
    assert_eq!(filters[1].loader, Some(cf::ModLoaderType::Forge));
    assert_eq!(filters[2].loader, Some(cf::ModLoaderType::NeoForge));
    assert_eq!(filters[2].game_version.as_deref(), Some("1.20.1"));
}

#[tokio::test]
async fn modrinth_requests_one_page_and_rejects_a_cursor_from_another_scope() {
    let catalog = Catalog {
        modrinth_paged: true,
        ..Catalog::default()
    };
    let project = ProjectRef::new(Platform::Modrinth, "example");
    let (first_page, next) =
        modrinth_versions(&catalog, &project, None, first(CandidateScope::All))
            .await
            .unwrap();
    assert_eq!(first_page.len(), 100);
    assert_eq!(catalog.modrinth.lock().unwrap().len(), 1);
    let wrong = VersionQuery {
        next: next.clone(),
        ..first(CandidateScope::Compatible)
    };
    assert!(matches!(
        modrinth_versions(&catalog, &project, None, wrong).await,
        Err(mr::CatalogError::InvalidRequest)
    ));
    let query = VersionQuery {
        next,
        ..first(CandidateScope::All)
    };
    let (second_page, next) = modrinth_versions(&catalog, &project, None, query)
        .await
        .unwrap();
    assert_eq!(second_page.len(), 13);
    assert_eq!(second_page[0].version.record.reference.id(), "version100");
    assert!(next.is_none());
    let requests = catalog.modrinth.lock().unwrap();
    assert_eq!(
        requests
            .iter()
            .map(|filters| filters.offset)
            .collect::<Vec<_>>(),
        [Some(0), Some(100)]
    );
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

fn first(scope: CandidateScope) -> VersionQuery {
    VersionQuery {
        scope,
        minecraft: None,
        next: None,
    }
}

fn fake_page(request: cf::PageRequest, game: &str) -> Result<cf::Page<cf::File>, cf::CatalogError> {
    let data: Vec<_> = (request.index()..120)
        .take(usize::from(request.size()))
        .map(|id| {
            json!({
                "id": id + 100, "modId": 5, "gameId": 432, "displayName": "File",
                "fileName": format!("{id}.jar"), "fileLength": 3, "isAvailable": true,
                "gameVersions": [game], "fileDate": "2026-01-01T00:00:00Z", "releaseType": 1,
            })
        })
        .collect();
    Ok(serde_json::from_value(json!({
        "pagination": {"index": request.index(), "pageSize": request.size(), "resultCount": data.len(), "totalCount": 120},
        "data": data
    })).unwrap())
}

#[tokio::test]
async fn curseforge_fetches_one_filtered_page_per_request() {
    let catalog = Catalog {
        paged: true,
        ..Catalog::default()
    };
    let project = ProjectRef::new(Platform::CurseForge, 5);
    let target = Target::new(vec!["fabric".into()], "1.21.11".into(), Channel::Release);
    let query = |next| VersionQuery {
        scope: CandidateScope::All,
        minecraft: Some("1.20.1".into()),
        next,
    };
    let (first, next) = curseforge_versions(&catalog, &project, Some(&target), query(None))
        .await
        .unwrap();
    assert_eq!(first.len(), 50);
    assert_eq!(*catalog.offsets.lock().unwrap(), [0]);
    let (second, next) = curseforge_versions(&catalog, &project, Some(&target), query(next))
        .await
        .unwrap();
    assert!(second.iter().any(|file| file.version.file_name == "50.jar"));
    assert!(next.is_some());
    assert_eq!(*catalog.offsets.lock().unwrap(), [0, 50]);
    assert!(
        catalog
            .curseforge
            .lock()
            .unwrap()
            .iter()
            .all(|filter| filter.game_version.as_deref() == Some("1.20.1"))
    );
    let foreign = VersionQuery {
        minecraft: Some("1.19.4".into()),
        ..query(next.clone())
    };
    assert!(matches!(
        curseforge_versions(&catalog, &project, Some(&target), foreign).await,
        Err(cf::CatalogError::InvalidRequest)
    ));
    assert_eq!(*catalog.offsets.lock().unwrap(), [0, 50]);
    let (last, continuation) = curseforge_versions(&catalog, &project, Some(&target), query(next))
        .await
        .unwrap();
    assert_eq!(last.len(), 20);
    assert!(continuation.is_none());
    assert_eq!(*catalog.offsets.lock().unwrap(), [0, 50, 100]);
}
