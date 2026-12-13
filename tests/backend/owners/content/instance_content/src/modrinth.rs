// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};

use axlauncher_content_index::Target;
use axlauncher_spi::modrinth::{
    Organization, UserHit, VersionFile, VersionFilters, VersionHashes, VersionId,
};
use axlauncher_storage::DataDir;

use super::*;
use axlauncher_spi::curseforge as cf;

use crate::{
    RemoteCoverage, ResolveContext,
    file_reads::LocalHash,
    ports::{ByHash, CurseForgeCatalog, FingerprintMatches, IconError, IconSource},
    resolve,
};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

const PROJECT: &str = "AABBCCDD";
const TEAM: &str = "AABBCCEE";
const GROUP: &str = "AABBCCFF";
const WRONG_HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const FILE_URL: &str = "https://cdn.modrinth.com/data/AABBCCDD/versions/installed/test.jar";

#[tokio::test]
async fn curseforge_identification_finishes_when_modrinth_is_offline() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let index = ContentIndex::new(&data);
    let path = root.path().join("example.jar");
    std::fs::write(&path, b"abc").unwrap();
    let hash: Sha1 = "a9993e364706816aba3e25717850c26c9cd0d89d".parse().unwrap();
    let stamp = axlauncher_content_index::FileStamp {
        size: 3,
        mtime_ns: axlauncher_content_index::unix_nanos(
            path.metadata().unwrap().modified().unwrap(),
        )
        .unwrap(),
    };
    let local = LocalHash::new(
        hash.clone(),
        axlauncher_domain::ResourceKind::Mod,
        path,
        Some(stamp),
        None,
    );
    let modern = Fake {
        lookup_error: Mutex::new(Some((1, CatalogError::Transport))),
        ..Fake::default()
    };
    let forge = crate::curseforge::TestCurseForge::default();
    let result = crate::identify_archives(
        &index,
        vec![local],
        Some(&modern),
        Some(&forge),
        std::time::Duration::from_secs(5),
    )
    .await;
    assert_eq!(result, (RemoteCoverage::Offline, RemoteCoverage::Complete));
    let session = index.session().unwrap();
    let hashes = std::slice::from_ref(&hash);
    assert_eq!(
        session
            .lookup_needs(hashes, MODRINTH, Freshen::Expired)
            .unwrap(),
        hashes
    );
    assert!(
        session
            .lookup_needs(hashes, Platform::CurseForge, Freshen::Expired)
            .unwrap()
            .is_empty()
    );
}

#[derive(Default)]
struct Fake {
    matched: Vec<Sha1>,
    lookup_error: Mutex<Option<(usize, CatalogError)>>,
    wrong_hash: bool,
    group: bool,
    failing_team_check: Option<usize>,
    team_checks: AtomicUsize,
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
        let call = {
            let mut requested = self.requested.lock().unwrap();
            requested.push(hashes.to_vec());
            requested.len()
        };
        let mut failure = self.lookup_error.lock().unwrap();
        if failure.as_ref().is_some_and(|(at, _)| call == *at)
            && let Some((_, error)) = failure.take()
        {
            return Err(error);
        }
        Ok(self
            .matched
            .iter()
            .filter(|hash| hashes.iter().any(|item| item == hash.as_str()))
            .map(|hash| {
                let mut version = example_version(
                    "installed",
                    self.reported_hash(hash),
                    "2026-01-01T00:00:00Z",
                );
                version.id = format!("installed{hash}");
                (hash.to_string(), version)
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
        if self.failing_team_check == Some(self.team_checks.fetch_add(1, Ordering::Relaxed) + 1) {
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
                let mut primary = example_version("primary", WRONG_HASH, "2026-01-03T00:00:00Z");
                primary.files[0].primary = false;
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
            url: FILE_URL.into(),
            size: 3,
            primary: true,
            file_type: None,
            hashes: VersionHashes {
                sha1: Some(sha1.into()),
                sha512: Some("ab".repeat(64)),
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
    run_hashes(
        index,
        catalog,
        hashes.iter().cloned().map(LocalHash::synthetic),
        mode,
        target,
        None::<&UnusedCurseForge>,
    )
    .await
}

async fn run_hashes(
    index: &ContentIndex,
    catalog: &Fake,
    hashes: impl IntoIterator<Item = LocalHash>,
    mode: Freshen,
    target: Option<&Target>,
    forge: Option<&impl CurseForgeCatalog>,
) -> RemoteCoverage {
    let (send, receive) = mpsc::unbounded_channel();
    let (progress, _received) = mpsc::unbounded_channel();
    for hash in hashes {
        assert!(send.send(hash).is_ok());
    }
    drop(send);
    let stop = CancellationToken::new();
    let context = ResolveContext {
        catalog,
        forge,
        icons: &UnusedIcons,
        include_icons: true,
        progress: &progress,
        mode,
        target,
        stop: &stop,
    };
    resolve(index.clone(), receive, context).await
}

#[path = "modrinth/files.rs"]
mod files;
#[path = "modrinth/lookups.rs"]
mod lookups;
#[path = "modrinth/project_cache.rs"]
mod project_cache;
