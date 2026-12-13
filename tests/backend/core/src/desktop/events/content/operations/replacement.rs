// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::Platform;
use std::{fs, path::Path, time::SystemTime};

use axlauncher_content_index::{
    CacheRow, Channel, ContentIndex, ContentPath, Dependency, DependencyKind, FileStamp, Lookup,
    Sha1, unix_nanos,
};
use axlauncher_download_spi::{DownloadFailure, DownloadJob, ExtraDigest};
use axlauncher_spi::curseforge::{File, FileHash, FileReleaseType};
use axlauncher_storage::ManagedFile;

use super::*;
use crate::desktop::{
    content::{DesktopContent, runtime, tests::fixture},
    events::DesktopLifecycle,
};

const OLD: &str = "mods/example.jar.disabled";
const NEW: &str = "mods/next.jar.disabled";
const SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
const FINGERPRINT: u32 = 17;

#[test]
fn a_disabled_pack_owned_mod_cannot_stage_a_replacement() {
    use axlauncher_domain::pack::{LockedFile, PackPath};
    let fixture = Fixture::new();
    let index = ContentIndex::new(&fixture.content.data);
    let cache = fixture.instance.read_cache().unwrap();
    let lock = PackLock {
        files: std::collections::BTreeMap::from([(
            PackPath::parse("mods/example.jar").unwrap(),
            LockedFile {
                sha1: "b".repeat(40),
                size: 3,
                origin: None,
                option: None,
                preserved: false,
            },
        )]),
    };
    let select = || ContentSelection {
        relative_path: OLD.into(),
        sha1: Some(SHA1.parse().unwrap()),
    };
    assert!(matches!(
        Installed::from_cache(index.session().as_ref(), &cache, select(), Some(&lock)),
        Err(SwitchOutcome::PackOwned)
    ));
    assert!(Installed::from_cache(index.session().as_ref(), &cache, select(), None).is_ok());
}

struct Fixture {
    _root: tempfile::TempDir,
    _lifecycle: DesktopLifecycle,
    instance: ContentInstance,
    content: DesktopContent,
    installed: Installed,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let data = DataDir::isolated(root.path()).unwrap();
        let instance = fixture(&data);
        let lifecycle = DesktopLifecycle::start().unwrap();
        let content = crate::desktop::bootstrap::content_client(&lifecycle.events()).bind(data);
        let path = instance.directory().join(OLD);
        fs::rename(instance.directory().join("mods/example.jar"), &path).unwrap();
        let metadata = path.metadata().unwrap();
        let stamp = FileStamp {
            size: metadata.len(),
            mtime_ns: unix_nanos(metadata.modified().unwrap()).unwrap(),
        };
        let sha1: Sha1 = SHA1.parse().unwrap();
        let rows = [(
            ContentPath::new(OLD.into()).unwrap(),
            CacheRow {
                stamp,
                sha1: Some(sha1.clone()),
            },
        )]
        .into();
        Cache::default()
            .save(
                &instance.cache_path(),
                &rows,
                unix_nanos(SystemTime::now()).unwrap(),
                false,
            )
            .unwrap();
        let cache = instance.read_cache().unwrap();
        let index = ContentIndex::new(&content.data);
        let record = record(100, "example.jar");
        let lookup = Lookup {
            sha1: sha1.clone(),
            platform: Platform::CurseForge,
            version: Some(record.reference.clone()),
        };
        index
            .session()
            .unwrap()
            .store(&[record], &[], &[lookup], &[])
            .unwrap();
        let installed = Installed::from_cache(
            index.session().as_ref(),
            &cache,
            ContentSelection {
                relative_path: OLD.into(),
                sha1: Some(sha1),
            },
            None,
        )
        .unwrap_or_else(|outcome| panic!("{outcome:?}"));
        Self {
            _root: root,
            _lifecycle: lifecycle,
            instance,
            content,
            installed,
        }
    }
}

fn record(id: u32, name: &str) -> VersionRecord {
    VersionRecord {
        reference: VersionRef::new(Platform::CurseForge, id),
        project: ProjectRef::new(Platform::CurseForge, 5),
        label: name.into(),
        channel: Channel::Release,
        published_at: i64::from(id),
        primary_sha1: None,
        file_name: Some(name.into()),
        loaders: vec![],
        game_versions: vec![],
        dependencies: vec![],
        files: Vec::new(),
    }
}

fn published(direct: bool) -> PublishedVersion {
    let file = File {
        id: 200,
        mod_id: 5,
        game_id: 432,
        display_name: "next".into(),
        file_name: "next.jar".into(),
        file_length: 3,
        download_url: None,
        is_available: direct,
        game_versions: vec![],
        file_date: None,
        file_fingerprint: Some(FINGERPRINT),
        release_type: Some(FileReleaseType::Release),
        download_count: None,
        is_server_pack: None,
        server_pack_file_id: None,
        sortable_game_versions: vec![],
        dependencies: vec![],
        hashes: vec![FileHash {
            algo: FileHash::SHA1,
            value: "589c22335a381f122d129225f5c0ba3056ed5811".into(),
        }],
    };
    let mut record = record(file.id, &file.file_name);
    record.dependencies.push(Dependency {
        project: Some(ProjectRef::new(Platform::CurseForge, 33)),
        version: None,
        kind: DependencyKind::Required,
    });
    PublishedVersion {
        record,
        file_name: file.file_name.clone(),
        download: DownloadSource::curseforge(&file),
    }
}

struct Transfer(bool);

impl FileDownloader for Transfer {
    async fn download(
        &self,
        job: DownloadJob<'_>,
        _: Option<ExtraDigest>,
    ) -> Result<(), DownloadFailure> {
        if !self.0 {
            return Err("unreachable provider".into());
        }
        assert_eq!(job.size, Some(3));
        assert!(job.sources[0].starts_with("https://edge.forgecdn.net/"));
        fs::write(job.destination, b"def").unwrap();
        Ok(())
    }
}

#[test]
fn switch_preserves_disabled_state_and_seeds_the_downloaded_version() {
    let Fixture {
        _root,
        _lifecycle,
        instance,
        content,
        installed,
    } = Fixture::new();
    let version = published(true);
    let expected = version.record.reference.clone();
    let digest = version
        .download
        .as_ref()
        .unwrap()
        .sha1
        .as_ref()
        .unwrap()
        .parse()
        .unwrap();
    let staged = runtime()
        .unwrap()
        .block_on(stage_download(
            &content.data,
            &instance,
            installed,
            version,
            &BTreeSet::new(),
            &Transfer(true),
        ))
        .unwrap_or_else(|outcome| panic!("{outcome:?}"));
    let _operation = content.tasks.admit_operation(instance.directory()).unwrap();
    let (replaced, missing_required) = staged
        .commit(&content.data, &content.tasks, &instance)
        .unwrap();
    assert_eq!(replaced.relative_path, NEW);
    assert_eq!(
        missing_required,
        [ProjectRef::new(Platform::CurseForge, 33)]
    );
    assert_eq!(fs::read(instance.directory().join(NEW)).unwrap(), b"def");
    assert!(!instance.directory().join(OLD).exists());
    let index = ContentIndex::new(&content.data);
    let session = index.session().unwrap();
    assert_eq!(session.fingerprint(&digest).unwrap(), Some(FINGERPRINT));
    let record = session
        .describe(&[digest], None)
        .unwrap()
        .remove(0)
        .installed
        .unwrap();
    assert_eq!(record.reference, expected);
    assert_eq!(record.dependencies.len(), 1);
    assert_stage_empty(instance.directory());
}

#[test]
fn failed_and_manual_downloads_keep_the_installed_file() {
    for direct in [false, true] {
        let Fixture {
            _root,
            _lifecycle,
            instance,
            content,
            installed,
        } = Fixture::new();
        let result = runtime().unwrap().block_on(stage_download(
            &content.data,
            &instance,
            installed,
            published(direct),
            &BTreeSet::new(),
            &Transfer(false),
        ));
        assert!(matches!(result, Err(SwitchOutcome::DownloadFailed(_))) == direct);
        assert!(matches!(result, Err(SwitchOutcome::ManualOnly)) != direct);
        assert_eq!(fs::read(instance.directory().join(OLD)).unwrap(), b"abc");
        assert_stage_empty(instance.directory());
    }
}

#[test]
fn a_collision_preserves_both_existing_files() {
    let Fixture {
        _root,
        _lifecycle,
        instance,
        content,
        installed,
    } = Fixture::new();
    fs::write(instance.directory().join(NEW), b"existing").unwrap();
    let staged = runtime()
        .unwrap()
        .block_on(stage_download(
            &content.data,
            &instance,
            installed,
            published(true),
            &BTreeSet::new(),
            &Transfer(true),
        ))
        .unwrap_or_else(|outcome| panic!("{outcome:?}"));
    let _operation = content.tasks.admit_operation(instance.directory()).unwrap();
    assert_eq!(
        staged.commit(&content.data, &content.tasks, &instance),
        Err(SwitchOutcome::TargetExists)
    );
    assert_eq!(
        fs::read(instance.directory().join(NEW)).unwrap(),
        b"existing"
    );
    assert_eq!(fs::read(instance.directory().join(OLD)).unwrap(), b"abc");
    assert_stage_empty(instance.directory());
}

fn assert_stage_empty(instance: &Path) {
    let stage = ManagedFile::InstanceContentStaging.path(instance);
    assert!(!stage.exists() || stage.read_dir().unwrap().next().is_none());
}
