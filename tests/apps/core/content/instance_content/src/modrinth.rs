// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Mutex;

use axlauncher_spi::modrinth::{
    Organization, UserHit, VersionFile, VersionFilters, VersionHashes, VersionId,
};
use axlauncher_storage::DataDir;

use super::*;
use axlauncher_spi::curseforge as cf;

use crate::ports::{ByHash, FingerprintMatches, IconError};

const PROJECT: &str = "AABBCCDD";
const TEAM: &str = "AABBCCEE";
const GROUP: &str = "AABBCCFF";
const WRONG_HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[derive(Default)]
struct Fake {
    matched: Option<Sha1>,
    lookup_error: Mutex<Option<CatalogError>>,
    wrong_hash: bool,
    group: bool,
    team_fails: bool,
    requested: Mutex<Vec<Vec<String>>>,
    compatible_requests: Mutex<Vec<UpdateFilters>>,
    omit_compatible: bool,
}

impl ModrinthCatalog for Fake {
    async fn project_versions(
        &self,
        _: &ProjectKey,
        _: &VersionFilters,
    ) -> Result<Vec<Version>, CatalogError> {
        unreachable!("no project version listing requested")
    }
    async fn versions_by_id(&self, _: &[VersionId]) -> Result<Vec<Version>, CatalogError> {
        unreachable!("no version lookup requested")
    }

    async fn versions(&self, hashes: &[String]) -> Result<ByHash<Version>, CatalogError> {
        self.requested.lock().unwrap().push(hashes.to_vec());
        if let Some(error) = self.lookup_error.lock().unwrap().take() {
            return Err(error);
        }
        Ok(self
            .matched
            .iter()
            .filter(|hash| hashes.iter().any(|item| item == hash.as_str()))
            .map(|hash| {
                (
                    hash.to_string(),
                    example_version(
                        "installed",
                        self.reported_hash(hash),
                        "2026-01-01T00:00:00Z",
                    ),
                )
            })
            .collect())
    }

    async fn projects(&self, _: &[ProjectKey]) -> Result<Vec<Project>, CatalogError> {
        Ok(vec![project(self.group)])
    }

    async fn teams(&self, ids: &[TeamId]) -> Result<Vec<Vec<Member>>, CatalogError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        if self.team_fails {
            return Err(CatalogError::Transport);
        }
        Ok(vec![vec![
            member("charlie", false, 1),
            member("owner", true, 5),
            member("beta", false, 1),
            member("alpha", false, 0),
        ]])
    }

    async fn organizations(&self, keys: &[ProjectKey]) -> Result<Vec<Organization>, CatalogError> {
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        Ok(vec![Organization {
            id: GROUP.into(),
            slug: "studio".into(),
            name: "Studio".into(),
            team_id: TEAM.into(),
            description: String::new(),
            icon_url: None,
            members: Vec::new(),
        }])
    }

    async fn updates(
        &self,
        hashes: &[String],
        filters: &UpdateFilters,
    ) -> Result<ByHash<Vec<Version>>, CatalogError> {
        if filters.loaders.is_some() {
            self.compatible_requests
                .lock()
                .unwrap()
                .push(filters.clone());
            return Ok(self.compatible(hashes));
        }
        assert!(filters.loaders.is_none() && filters.game_versions.is_none());
        Ok(hashes
            .iter()
            .map(|hash| {
                (
                    hash.clone(),
                    vec![
                        example_version("latest", hash, "2026-01-02T00:00:00Z"),
                        example_version("installed", hash, "2026-01-01T00:00:00Z"),
                    ],
                )
            })
            .collect())
    }
}

impl Fake {
    fn compatible(&self, hashes: &[String]) -> ByHash<Vec<Version>> {
        if self.omit_compatible {
            return BTreeMap::new();
        }
        hashes
            .iter()
            .map(|hash| {
                let primary = example_version("primary", WRONG_HASH, "2026-01-03T00:00:00Z");
                let mut secondary = example_version("secondary", hash, "2026-01-04T00:00:00Z");
                secondary.files[0].primary = false;
                (hash.clone(), vec![secondary, primary])
            })
            .collect()
    }

    fn reported_hash<'a>(&self, hash: &'a Sha1) -> &'a str {
        if self.wrong_hash {
            WRONG_HASH
        } else {
            hash.as_str()
        }
    }
}

fn project(group: bool) -> Project {
    Project {
        id: PROJECT.into(),
        slug: "demo".into(),
        title: "Demo".into(),
        description: String::new(),
        body: String::new(),
        project_type: "mod".into(),
        icon_url: None,
        downloads: 0,
        team: Some(TEAM.into()),
        organization: group.then(|| GROUP.into()),
        published: None,
        updated: None,
        followers: None,
        client_side: None,
        server_side: None,
        license: None,
        issues_url: None,
        source_url: None,
        wiki_url: None,
        discord_url: None,
        gallery: vec![],
        categories: vec![],
        additional_categories: vec![],
        game_versions: vec![],
        loaders: vec![],
    }
}

fn member(name: &str, owner: bool, ordering: i32) -> Member {
    Member {
        team_id: TEAM.into(),
        user: UserHit {
            id: name.into(),
            username: name.into(),
            avatar_url: None,
        },
        role: "Developer".into(),
        ordering: Some(ordering),
        is_owner: Some(owner),
    }
}

fn example_version(id: &str, sha1: &str, date: &str) -> Version {
    Version {
        id: id.into(),
        project_id: PROJECT.into(),
        name: id.into(),
        version_number: id.into(),
        version_type: VersionType::Release,
        date_published: date.into(),
        game_versions: vec!["1.21.11".into()],
        loaders: vec!["fabric".into()],
        files: vec![VersionFile {
            filename: "test.jar".into(),
            url: "https://example.invalid/test.jar".into(),
            size: 3,
            primary: true,
            file_type: None,
            hashes: VersionHashes {
                sha1: Some(sha1.into()),
                sha512: None,
            },
        }],
        changelog: None,
        changelog_url: None,
        author_id: None,
        status: None,
        featured: None,
        downloads: None,
        dependencies: vec![],
    }
}

fn index() -> (tempfile::TempDir, ContentIndex) {
    let root = tempfile::tempdir().unwrap();
    let index = ContentIndex::new(&DataDir::isolated(root.path()).unwrap());
    (root, index)
}

fn hash(number: usize) -> Sha1 {
    format!("{number:040x}").parse().unwrap()
}

async fn run(
    index: &ContentIndex,
    catalog: &Fake,
    hashes: &[Sha1],
    mode: Freshen,
) -> RemoteCoverage {
    run_target(index, catalog, hashes, mode, None).await
}

struct UnusedCurseForge;

impl CurseForgeCatalog for UnusedCurseForge {
    async fn project_files(
        &self,
        _: u32,
        _: &cf::FileFilters,
        _: cf::PageRequest,
    ) -> Result<cf::Page<cf::File>, cf::CatalogError> {
        unreachable!("no project file listing requested")
    }

    fn configured(&self) -> bool {
        false
    }

    async fn fingerprints(&self, _: &[u32]) -> Result<FingerprintMatches, cf::CatalogError> {
        unreachable!("no CurseForge lookups requested")
    }

    async fn projects(&self, _: &[u32]) -> Result<Vec<cf::Mod>, cf::CatalogError> {
        unreachable!("no CurseForge projects requested")
    }

    async fn files(&self, _: &[u32]) -> Result<Vec<cf::File>, cf::CatalogError> {
        unreachable!("no CurseForge files requested")
    }
}

struct UnusedIcons;

impl IconSource for UnusedIcons {
    async fn icon(&self, _: &str) -> Result<Vec<u8>, IconError> {
        Err(IconError::Unavailable)
    }
}

async fn run_target(
    index: &ContentIndex,
    catalog: &Fake,
    hashes: &[Sha1],
    mode: Freshen,
    target: Option<&Target>,
) -> RemoteCoverage {
    let (send, receive) = mpsc::unbounded_channel();
    let (progress, _received) = mpsc::unbounded_channel();
    for hash in hashes {
        assert!(send.send(LocalHash::synthetic(hash.clone())).is_ok());
    }
    drop(send);
    let stop = CancellationToken::new();
    let context = ResolveContext {
        catalog,
        forge: None::<&UnusedCurseForge>,
        icons: &UnusedIcons,
        progress: &progress,
        mode,
        target,
        stop: &stop,
    };
    resolve(index.clone(), receive, context).await
}

#[tokio::test]
async fn compatible_updates_use_primary_files_and_cache_absence() {
    let (_root, index) = index();
    let hashes = [hash(2)];
    let target = Target::new(
        vec!["quilt".into(), "fabric".into()],
        "1.21.11".into(),
        Channel::Release,
    );
    let catalog = Fake {
        matched: Some(hashes[0].clone()),
        ..Fake::default()
    };
    for _ in 0..2 {
        assert_eq!(
            run_target(&index, &catalog, &hashes, Freshen::Expired, Some(&target)).await,
            RemoteCoverage::Modrinth
        );
    }
    {
        let requests = catalog.compatible_requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].loaders.as_deref().unwrap(), ["quilt", "fabric"]);
    }
    let updated = index.describe(&hashes, Some(&target)).unwrap().remove(0);
    assert_eq!(updated.update.unwrap().label, "primary");
    let catalog = Fake {
        omit_compatible: true,
        ..Fake::default()
    };
    assert_eq!(
        run_target(&index, &catalog, &hashes, Freshen::All, Some(&target)).await,
        RemoteCoverage::Modrinth
    );
    let checked = index.describe(&hashes, Some(&target)).unwrap().remove(0);
    assert!(checked.update_checked);
    assert!(checked.update.is_none());
}

#[tokio::test]
async fn progressive_batches_cache_definite_omissions() {
    let (_root, index) = index();
    let catalog = Fake::default();
    let hashes: Vec<_> = (0..130).map(hash).collect();
    assert_eq!(
        run(&index, &catalog, &hashes, Freshen::Expired).await,
        RemoteCoverage::Modrinth
    );
    let requested = catalog.requested.lock().unwrap();
    assert_eq!(
        requested.iter().map(Vec::len).collect::<Vec<_>>(),
        [16, 100, 14]
    );
    assert_eq!(
        requested.iter().flatten().cloned().collect::<Vec<_>>(),
        hashes.iter().map(ToString::to_string).collect::<Vec<_>>()
    );
    assert!(
        index
            .lookup_needs(&hashes, MODRINTH, Freshen::Expired)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        index
            .lookup_needs(&hashes, Platform::CurseForge, Freshen::Expired)
            .unwrap(),
        hashes
    );
}

#[tokio::test]
async fn provider_errors_and_incorrect_matches_leave_lookups_unresolved() {
    let (_root, index) = index();
    let hashes = [hash(1), hash(2)];
    for error in [
        CatalogError::Timeout,
        CatalogError::Transport,
        CatalogError::WorkerUnavailable,
        CatalogError::WorkerProtocol,
        CatalogError::InvalidRequest,
        CatalogError::InvalidResponse,
        CatalogError::NotFound,
        CatalogError::AccessDenied { status: 403 },
        CatalogError::Http { status: 500 },
    ] {
        let catalog = Fake {
            lookup_error: Mutex::new(Some(error)),
            ..Fake::default()
        };
        assert_eq!(
            run(&index, &catalog, &hashes, Freshen::Expired).await,
            RemoteCoverage::Offline
        );
        assert_eq!(
            index
                .lookup_needs(&hashes, MODRINTH, Freshen::Expired)
                .unwrap(),
            hashes
        );
    }
    let limited = Fake {
        lookup_error: Mutex::new(Some(CatalogError::RateLimited {
            retry_after_seconds: 7,
        })),
        ..Fake::default()
    };
    assert_eq!(
        run(&index, &limited, &hashes, Freshen::Expired).await,
        RemoteCoverage::RateLimited {
            retry_after_seconds: 7
        }
    );
    let wrong = Fake {
        matched: Some(hashes[1].clone()),
        wrong_hash: true,
        ..Fake::default()
    };
    assert_eq!(
        run(&index, &wrong, &hashes, Freshen::Expired).await,
        RemoteCoverage::Offline
    );
    assert_eq!(
        index
            .lookup_needs(&hashes, MODRINTH, Freshen::Expired)
            .unwrap(),
        hashes
    );
}

#[tokio::test]
async fn authors_and_project_wide_latest_replace_together_after_success() {
    let (_root, index) = index();
    let hashes = [hash(2)];
    let catalog = Fake {
        matched: Some(hashes[0].clone()),
        ..Fake::default()
    };
    assert_eq!(
        run(&index, &catalog, &hashes, Freshen::Expired).await,
        RemoteCoverage::Modrinth
    );
    let first = index.describe(&hashes, None).unwrap().remove(0);
    assert_eq!(
        first.project.as_ref().unwrap().authors,
        ["owner", "alpha", "beta", "charlie"]
    );
    assert_eq!(first.latest.as_ref().unwrap().label, "latest");
    let failure = Fake {
        team_fails: true,
        ..Fake::default()
    };
    assert_eq!(
        run(&index, &failure, &hashes, Freshen::All).await,
        RemoteCoverage::Offline
    );
    assert_eq!(index.describe(&hashes, None).unwrap(), [first]);
    let organization = Fake {
        group: true,
        ..Fake::default()
    };
    assert_eq!(
        run(&index, &organization, &hashes, Freshen::All).await,
        RemoteCoverage::Modrinth
    );
    assert_eq!(
        index.describe(&hashes, None).unwrap()[0]
            .project
            .as_ref()
            .unwrap()
            .authors,
        ["Studio"]
    );
}
