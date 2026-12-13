// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, ProjectRef};
use std::{
    cell::Cell,
    fs,
    time::{Duration, SystemTime},
};

use axlauncher_content_index::{
    CacheRow, Channel, ContentPath, FileStamp, Lookup, Sha1, VersionRecord, unix_nanos,
};
use axlauncher_download_spi::{DownloadFailure, DownloadJob, ExtraDigest, PackOrigins};
use axlauncher_instance_content::operations::DownloadSource;
use axlauncher_storage::ManagedFile;

use super::*;
use crate::desktop::{
    content::{runtime, tests::fixture},
    events::DesktopLifecycle,
};

const SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
const NEW_SHA1: &str = "589c22335a381f122d129225f5c0ba3056ed5811";

#[derive(Default)]
struct Downloads {
    active: Cell<usize>,
    peak: Cell<usize>,
    started: Cell<usize>,
}

impl FileDownloader for Downloads {
    async fn download(
        &self,
        job: DownloadJob<'_>,
        _: Option<ExtraDigest>,
    ) -> Result<(), DownloadFailure> {
        let order = self.started.get();
        self.started.set(order + 1);
        self.active.set(self.active.get() + 1);
        self.peak.set(self.peak.get().max(self.active.get()));
        tokio::time::sleep(if order == 0 {
            Duration::from_millis(40)
        } else {
            Duration::from_millis(5)
        })
        .await;
        self.active.set(self.active.get() - 1);
        if job.destination.ends_with("fail.jar") {
            return Err("failed fake transfer".into());
        }
        fs::write(job.destination, b"def").unwrap();
        Ok(())
    }
}

fn record(id: &str, name: &str) -> VersionRecord {
    VersionRecord {
        reference: VersionRef::new(Platform::Modrinth, id),
        project: ProjectRef::new(Platform::Modrinth, "example"),
        label: id.into(),
        channel: Channel::Release,
        published_at: 0,
        primary_sha1: None,
        file_name: Some(name.into()),
        loaders: vec![],
        game_versions: vec![],
        dependencies: vec![],
        files: Vec::new(),
    }
}

fn published(id: &str, name: &str, direct: bool) -> PublishedVersion {
    let url = format!("https://cdn.modrinth.com/data/example/versions/{id}/{name}")
        .parse()
        .unwrap();
    let download = direct.then_some(DownloadSource {
        url,
        origins: PackOrigins::Modrinth,
        size: 3,
        sha1: Some(NEW_SHA1.into()),
        digest: None,
        fingerprint: None,
    });
    PublishedVersion {
        record: record(id, name),
        file_name: name.into(),
        download,
    }
}

fn selections(
    instance: &ContentInstance,
    index: &ContentIndex,
    references: &[&VersionRef],
) -> Vec<SelectedItem> {
    let sha1: Sha1 = SHA1.parse().unwrap();
    let installed = record("installed", "example.jar");
    let lookup = Lookup {
        sha1: sha1.clone(),
        platform: Platform::Modrinth,
        version: Some(installed.reference.clone()),
    };
    let session = index.session().unwrap();
    session.store(&[installed], &[], &[lookup], &[]).unwrap();
    let mods = ManagedFile::InstanceMods.path(instance.directory());
    let mut rows = BTreeMap::new();
    let mut paths = Vec::new();
    for item in 0..references.len() {
        let name = format!("custom-{item}.jar");
        let path = mods.join(&name);
        fs::write(&path, b"abc").unwrap();
        let relative = format!("mods/{name}");
        let stamp = FileStamp {
            size: 3,
            mtime_ns: unix_nanos(path.metadata().unwrap().modified().unwrap()).unwrap(),
        };
        rows.insert(
            ContentPath::new(relative.clone()).unwrap(),
            CacheRow {
                stamp,
                sha1: Some(sha1.clone()),
            },
        );
        paths.push(relative);
    }
    Cache::default()
        .save(
            &instance.cache_path(),
            &rows,
            unix_nanos(SystemTime::now()).unwrap(),
            false,
        )
        .unwrap();
    let cache = instance.read_cache().unwrap();
    paths
        .into_iter()
        .zip(references)
        .map(|(path, version)| {
            let selection = ContentSelection {
                relative_path: path.clone(),
                sha1: Some(sha1.clone()),
            };
            let installed = Installed::from_cache(Ok(&session), &cache, selection, None)
                .unwrap_or_else(|outcome| panic!("{outcome:?}"));
            SelectedItem {
                path,
                plan: Ok((installed, (*version).clone())),
            }
        })
        .collect()
}

#[test]
fn upgrades_download_concurrently_and_replace_in_selection_order() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instance = fixture(&data);
    let lifecycle = DesktopLifecycle::start().unwrap();
    let content = crate::desktop::bootstrap::content_client(&lifecycle.events()).bind(data.clone());
    let [good, bad, manual] = [
        published("good", "same.jar", true),
        published("bad", "fail.jar", true),
        published("manual", "manual.jar", false),
    ];
    let refs = [
        &good.record.reference,
        &good.record.reference,
        &bad.record.reference,
        &good.record.reference,
        &good.record.reference,
        &manual.record.reference,
    ];
    let selections = selections(&instance, &ContentIndex::new(&data), &refs);
    let versions = [good, bad, manual]
        .into_iter()
        .map(|version| (version.record.reference.clone(), Ok(version)))
        .collect();
    let downloads = Downloads::default();
    let staged = runtime().unwrap().block_on(stage_batch(
        &data,
        &instance,
        &BTreeSet::new(),
        selections,
        &versions,
        [&downloads, &downloads],
    ));
    assert_eq!(downloads.peak.get(), 5);
    assert_eq!(downloads.started.get(), 5);
    let _operation = content.tasks.admit_operation(instance.directory()).unwrap();
    let writer = ContentWriter {
        data,
        tasks: content.tasks,
    };
    let (result, terminal) = writer.commit_upgrade(&instance, staged);
    assert_eq!(
        terminal,
        OperationOutcome::Completed {
            succeeded: 1,
            failed: 5
        }
    );
    assert_eq!(result.items[0].relative_path, "mods/custom-0.jar");
    assert!(matches!(
        result.items[0].outcome,
        SwitchOutcome::Replaced(_)
    ));
    assert_eq!(result.items[1].outcome, SwitchOutcome::TargetExists);
    assert!(matches!(
        result.items[2].outcome,
        SwitchOutcome::DownloadFailed(_)
    ));
    assert_eq!(result.items[5].outcome, SwitchOutcome::ManualOnly);
    assert_files(&instance);
}

fn assert_files(instance: &ContentInstance) {
    assert_eq!(
        fs::read(instance.directory().join("mods/same.jar")).unwrap(),
        b"def"
    );
    assert_eq!(
        fs::read(instance.directory().join("mods/custom-1.jar")).unwrap(),
        b"abc"
    );
}
