// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::Platform;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Mutex,
};

use axlauncher_content_index::Channel;
use axlauncher_spi::{curseforge as cf, modrinth as mr};
use serde_json::json;

use super::*;
use crate::ports::{ByHash, FingerprintMatches};

#[path = "plan/root_fallback.rs"]
mod root_fallback;

const GAME: &str = "1.21.1";
const HASH: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";

#[derive(Default)]
struct Catalog {
    versions: BTreeMap<String, Vec<serde_json::Value>>,
    offline: BTreeSet<String>,
    deleted: BTreeSet<String>,
    forge: BTreeMap<u32, serde_json::Value>,
    forge_offline: bool,
    batches: Mutex<Vec<Vec<String>>>,
}

impl ModrinthCatalog for Catalog {
    async fn project_versions(
        &self,
        project: &mr::ProjectKey,
        filters: &mr::VersionFilters,
    ) -> Result<Vec<mr::Version>, mr::CatalogError> {
        if self.offline.contains(project.as_str()) {
            return Err(mr::CatalogError::Transport);
        }
        if self.deleted.contains(project.as_str()) {
            return Err(mr::CatalogError::NotFound);
        }
        Ok(self
            .versions
            .get(project.as_str())
            .into_iter()
            .flatten()
            .skip(filters.offset.unwrap_or_default() as usize)
            .take(filters.limit.map_or(usize::MAX, usize::from))
            .cloned()
            .map(|value| serde_json::from_value(value).unwrap())
            .collect())
    }
    async fn versions_by_id(
        &self,
        ids: &[mr::VersionId],
    ) -> Result<Vec<mr::Version>, mr::CatalogError> {
        let ids: Vec<_> = ids.iter().map(|id| id.as_str().to_owned()).collect();
        self.batches.lock().unwrap().push(ids.clone());
        Ok(self
            .versions
            .values()
            .flatten()
            .filter(|version| {
                version["id"]
                    .as_str()
                    .is_some_and(|id| ids.iter().any(|requested| requested == id))
            })
            .cloned()
            .map(|value| serde_json::from_value(value).unwrap())
            .collect())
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
        _: &cf::FileFilters,
        page: cf::PageRequest,
    ) -> Result<cf::Page<cf::File>, cf::CatalogError> {
        if self.forge_offline {
            return Err(cf::CatalogError::Transport);
        }
        let data: Vec<_> = self.forge.get(&id).into_iter().cloned().collect();
        Ok(serde_json::from_value(json!({
            "data": data,
            "pagination": { "index": page.index(), "pageSize": page.size(), "resultCount": data.len(), "totalCount": data.len() },
        })).unwrap())
    }
    fn configured(&self) -> bool {
        !self.forge.is_empty()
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

fn reference(id: &str) -> ProjectRef {
    ProjectRef::new(Platform::Modrinth, id)
}

fn edge(project: Option<&str>, version: Option<&str>, kind: &str) -> mr::VersionDependency {
    serde_json::from_value(
        json!({"project_id": project, "version_id": version, "dependency_type": kind}),
    )
    .unwrap()
}

fn version(project: &str, id: &str, dependencies: Vec<mr::VersionDependency>) -> serde_json::Value {
    json!({
        "id": id, "project_id": project, "name": id, "version_number": id,
        "version_type": "release", "date_published": "2026-02-01T00:00:00Z", "downloads": 0,
        "game_versions": [GAME], "loaders": ["fabric"], "dependencies": dependencies,
        "files": [{"hashes": {"sha1": HASH}, "url": "https://cdn.modrinth.com/mod.jar", "filename": format!("{project}.jar"), "primary": true, "size": 3}]
    })
}

fn request(roots: &[&str]) -> PlanRequest<u32> {
    PlanRequest {
        roots: roots.iter().map(|id| reference(id)).collect(),
        accepted_optionals: Vec::new(),
        target: Target::new(vec!["fabric".into()], GAME.into(), Channel::Release),
        channel: ChannelPolicy::Release,
        basis: 17,
        installed: InstalledSet::default(),
        equivalences: Vec::new(),
    }
}

fn projects(plan: &ContentPlan<u32>) -> Vec<&str> {
    plan.install()
        .iter()
        .map(|item| item.record.project.id())
        .collect()
}

#[tokio::test]
async fn diamond_and_cycle_deduplicate_and_ignore_incompatible_edges() {
    let mut catalog = Catalog::default();
    for (project, dependencies) in [
        (
            "root",
            vec![
                edge(Some("left"), None, "required"),
                edge(Some("right"), None, "required"),
                edge(Some("deleted"), None, "incompatible"),
            ],
        ),
        ("left", vec![edge(Some("shared"), None, "required")]),
        ("right", vec![edge(Some("shared"), None, "required")]),
        ("shared", vec![edge(Some("root"), None, "required")]),
    ] {
        catalog.versions.insert(
            project.into(),
            vec![version(project, project, dependencies)],
        );
    }
    let result = plan(Some(&catalog), &catalog, request(&["root"]))
        .await
        .unwrap();
    assert_eq!(projects(&result), ["left", "right", "root", "shared"]);
    assert_eq!(result.total_bytes(), 12);
    assert_eq!(*result.basis(), 17);
    assert!(result.unresolved().is_empty());
}

#[tokio::test]
async fn pinned_edges_are_batched_and_incompatible_pins_fall_back() {
    let mut catalog = Catalog::default();
    let mut wrong = version("fallback", "wrong", Vec::new());
    wrong["game_versions"] = json!(["1.20.1"]);
    catalog.versions.extend([
        (
            "root".into(),
            vec![version(
                "root",
                "rootver",
                vec![
                    edge(None, Some("fixed"), "required"),
                    edge(Some("fallback"), Some("wrong"), "required"),
                ],
            )],
        ),
        (
            "pinned".into(),
            vec![version("pinned", "fixed", Vec::new())],
        ),
        (
            "fallback".into(),
            vec![wrong, version("fallback", "right", Vec::new())],
        ),
    ]);
    let result = plan(Some(&catalog), &catalog, request(&["root"]))
        .await
        .unwrap();
    assert_eq!(projects(&result), ["fallback", "pinned", "root"]);
    assert_eq!(result.install()[0].record.reference.id(), "right");
    assert_eq!(result.notes()[0].kind, PlanNoteKind::PinnedFallback);
    assert_eq!(catalog.batches.into_inner().unwrap(), [["fixed", "wrong"]]);
}

#[tokio::test]
async fn resolves_disabled_quilt_substitutes_and_replans_accepted_optionals() {
    let mut catalog = Catalog::default();
    catalog.versions.extend([
        (
            "root".into(),
            vec![version(
                "root",
                "rootver",
                vec![
                    edge(Some("P7dR8mSH"), None, "required"),
                    edge(Some("extra"), None, "optional"),
                ],
            )],
        ),
        (
            "extra".into(),
            vec![version("extra", "extraver", Vec::new())],
        ),
    ]);
    catalog.versions.insert(
        "qvIfYCYJ".into(),
        vec![version(
            "qvIfYCYJ",
            "quilt123",
            vec![edge(Some("leaf"), None, "required")],
        )],
    );
    catalog.versions.insert(
        "leaf".into(),
        vec![version("leaf", "leaf-version", Vec::new())],
    );
    let input = || {
        let mut request = request(&["root"]);
        request.target = Target::new(
            vec!["quilt".into(), "fabric".into()],
            GAME.into(),
            Channel::Release,
        );
        request.installed.0.push(InstalledFile {
            project: reference("qvIfYCYJ"),
            version: Some(VersionRef::new(Platform::Modrinth, "quilt123")),
            sha1: HASH.parse().unwrap(),
            path: ContentPath::new("mods/quilt.jar.disabled".into()).unwrap(),
            stamp: FileStamp {
                size: 3,
                mtime_ns: 0,
            },
            enabled: false,
        });
        request
    };
    let result = plan(Some(&catalog), &catalog, input()).await.unwrap();
    assert_eq!(projects(&result), ["leaf", "root"]);
    assert!(result.unresolved().is_empty());
    assert_eq!(result.enable()[0].project, reference("qvIfYCYJ"));
    assert_eq!(result.optional()[0].project, reference("extra"));
    let mut accepted = input();
    accepted.accepted_optionals.push(reference("extra"));
    let result = plan(Some(&catalog), &catalog, accepted).await.unwrap();
    assert_eq!(projects(&result), ["extra", "leaf", "root"]);
    assert_eq!(result.optional()[0].project, reference("extra"));
}

#[tokio::test]
async fn a_required_project_is_not_repeated_as_an_optional_suggestion() {
    let mut catalog = Catalog::default();
    catalog.versions.extend([
        (
            "copycats".into(),
            vec![version(
                "copycats",
                "copycats-version",
                vec![edge(Some("create"), None, "required")],
            )],
        ),
        (
            "sable".into(),
            vec![version(
                "sable",
                "sable-version",
                vec![edge(Some("create"), None, "optional")],
            )],
        ),
        (
            "create".into(),
            vec![version("create", "create-version", Vec::new())],
        ),
    ]);
    for accepted_optionals in [Vec::new(), vec![reference("create")]] {
        let mut input = request(&["sable", "copycats"]);
        input.accepted_optionals = accepted_optionals;
        let result = plan(Some(&catalog), &catalog, input).await.unwrap();
        assert_eq!(projects(&result), ["copycats", "create", "sable"]);
        assert!(result.optional().is_empty());
    }
}

#[tokio::test]
async fn reports_deleted_projects_and_widens_selected_projects_to_beta() {
    let mut catalog = Catalog::default();
    catalog.deleted.insert("deleted".into());
    let mut beta = version("preview", "beta", Vec::new());
    beta["version_type"] = json!("beta");
    catalog.versions.insert("preview".into(), vec![beta]);
    let result = plan(Some(&catalog), &catalog, request(&["preview", "deleted"]))
        .await
        .unwrap();
    assert_eq!(projects(&result), ["preview"]);
    assert_eq!(result.notes()[0].kind, PlanNoteKind::PreRelease);
    assert_eq!(
        result.unresolved()[0].reason,
        UnresolvedReason::ProjectUnavailable
    );
}

#[path = "plan/equivalences.rs"]
mod equivalences;

#[tokio::test]
async fn dependency_planning_finds_a_release_after_a_page_of_prereleases() {
    let mut catalog = Catalog::default();
    catalog.versions.insert(
        "root".into(),
        vec![version(
            "root",
            "root-version",
            vec![edge(Some("dep"), None, "required")],
        )],
    );
    let mut versions: Vec<_> = (0..100)
        .map(|index| {
            let mut item = version("dep", &format!("beta-{index}"), Vec::new());
            item["version_type"] = json!("beta");
            item
        })
        .collect();
    versions.push(version("dep", "stable", Vec::new()));
    catalog.versions.insert("dep".into(), versions);

    let result = plan(Some(&catalog), &catalog, request(&["root"]))
        .await
        .unwrap();
    assert!(result.unresolved().is_empty());
    assert_eq!(projects(&result), ["dep", "root"]);
    assert_eq!(result.install()[0].record.reference.id(), "stable");
}
