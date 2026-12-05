// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{fs, path::PathBuf};

use axlauncher_download_spi::{DownloadFailure, DownloadJob, DownloadMode, ExtraDigest};
use axlauncher_scheduler_backend::Cancellation;
use axlauncher_storage::{DataPath, ManagedFile};
use tokio::sync::Notify;

use crate::desktop::{bootstrap::content_client, events::DesktopLifecycle};

use super::super::plan::{plan_fixture, plan_fixture_for};
use super::*;

struct Fixture {
    _root: tempfile::TempDir,
    lifecycle: DesktopLifecycle,
    instance: ContentInstance,
    data: DataDir,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let data = DataDir::isolated(root.path()).unwrap();
        let profiles = data.path(DataPath::Profiles);
        profile::create(
            profiles,
            "Mods",
            profile::Game::new("1.21.11").with_loader("fabric", None),
        )
        .unwrap();
        let instance = ContentInstance::new(&profile::discover(profiles).instances.remove(0));
        Self {
            _root: root,
            lifecycle: DesktopLifecycle::start().unwrap(),
            instance,
            data,
        }
    }

    fn writer(&self) -> ContentWriter {
        ContentWriter {
            data: self.data.clone(),
            tasks: self.lifecycle.events().content_tasks().clone(),
        }
    }

    fn mods(&self) -> PathBuf {
        ManagedFile::InstanceMods.path(self.instance.directory())
    }
}

struct Download;

impl FileDownloader for Download {
    async fn download(
        &self,
        job: DownloadJob<'_>,
        digest: Option<ExtraDigest>,
    ) -> Result<(), DownloadFailure> {
        assert_eq!(job.mode, DownloadMode::Batch);
        digest.unwrap().verify(&b"abc"[..]).unwrap();
        fs::write(job.destination, b"abc").unwrap();
        Ok(())
    }
}

#[tokio::test]
async fn the_finalizer_publishes_all_verified_files() {
    let fixture = Fixture::new();
    let plan = plan_fixture(fixture.instance.clone(), &["first", "second"]).await;
    let directory = fixture
        .instance
        .files(&fixture.data)
        .unwrap()
        .stage()
        .unwrap();
    download_all(&plan, directory.path(), [&Download, &Download])
        .await
        .unwrap();
    let writer = fixture.writer();
    let _hold = writer
        .tasks
        .admit_operation(fixture.instance.game_directory())
        .unwrap();
    let staged = StagedInstall {
        plan,
        directory: Some(directory),
    };
    let (_, outcome) = writer.commit_install(&fixture.instance, staged).unwrap();
    assert_eq!(
        outcome,
        OperationOutcome::Completed {
            succeeded: 2,
            failed: 0
        }
    );
    assert_eq!(fs::read(fixture.mods().join("first.jar")).unwrap(), b"abc");
    assert_eq!(fs::read(fixture.mods().join("second.jar")).unwrap(), b"abc");
}

#[tokio::test]
async fn the_finalizer_rejects_a_stale_review_without_publishing() {
    let fixture = Fixture::new();
    let plan = plan_fixture(fixture.instance.clone(), &["first", "second"]).await;
    let directory = fixture
        .instance
        .files(&fixture.data)
        .unwrap()
        .stage()
        .unwrap();
    download_all(&plan, directory.path(), [&Download, &Download])
        .await
        .unwrap();
    fs::create_dir(fixture.mods()).unwrap();
    fs::write(fixture.mods().join("external.jar"), b"external").unwrap();
    let writer = fixture.writer();
    let _hold = writer
        .tasks
        .admit_operation(fixture.instance.game_directory())
        .unwrap();
    assert!(matches!(
        writer.commit_install(
            &fixture.instance,
            StagedInstall {
                plan,
                directory: Some(directory)
            }
        ),
        Err(OperationError::Stale)
    ));
    assert_eq!(
        fs::read(fixture.mods().join("external.jar")).unwrap(),
        b"external"
    );
    assert_eq!(fs::read_dir(fixture.mods()).unwrap().count(), 1);
}

struct BlockedDownload<'a>(&'a Notify);

impl FileDownloader for BlockedDownload<'_> {
    async fn download(
        &self,
        job: DownloadJob<'_>,
        _: Option<ExtraDigest>,
    ) -> Result<(), DownloadFailure> {
        fs::write(job.destination, b"ab").unwrap();
        self.0.notify_one();
        std::future::pending().await
    }
}

#[tokio::test]
async fn cancel_during_download_keeps_the_instance_untouched() {
    let fixture = Fixture::new();
    let plan = plan_fixture(fixture.instance.clone(), &["first"]).await;
    let directory = fixture
        .instance
        .files(&fixture.data)
        .unwrap()
        .stage()
        .unwrap();
    let started = Notify::new();
    let transfer = BlockedDownload(&started);
    let cancellation = Cancellation::default();
    let result = tokio::select! {
        () = cancellation.cancelled() => Err(OperationError::Cancelled),
        result = download_all(&plan, directory.path(), [&transfer, &transfer]) => result,
        () = started.notified() => { cancellation.cancel(); Err(OperationError::Cancelled) }
    };
    assert_eq!(result, Err(OperationError::Cancelled));
    drop(directory);
    assert!(!fixture.mods().exists());
}

#[tokio::test]
async fn the_desktop_query_and_install_share_the_reviewed_basis() {
    let fixture = Fixture::new();
    let client = content_client(&fixture.lifecycle.events()).bind(fixture.data.clone());
    let plan = client
        .plan(
            &fixture.instance,
            profile::ContentDestination::Mods,
            Vec::new(),
            Vec::new(),
        )
        .await
        .unwrap();
    assert!(plan.unresolved().is_empty());
    fs::create_dir(fixture.mods()).unwrap();
    let (operation, admission) = client.install(plan).unwrap();
    admission.await.unwrap();
    let (_, tasks) = fixture.lifecycle.events().download_center().snapshot();
    assert_eq!(tasks.len(), 1);
    let result = operation.result().await;
    assert!(matches!(result, Err(OperationError::Stale)));
}

#[tokio::test]
async fn resource_and_shader_plans_publish_only_into_their_reviewed_folders() {
    let fixture = Fixture::new();
    fs::create_dir(fixture.mods()).unwrap();
    fs::write(fixture.mods().join("iris-release.jar"), b"iris").unwrap();
    for (destination, folder) in [
        (
            profile::ContentDestination::ResourcePacks,
            ManagedFile::InstanceResourcePacks,
        ),
        (
            profile::ContentDestination::ShaderPacks,
            ManagedFile::InstanceShaderPacks,
        ),
    ] {
        let plan = plan_fixture_for(fixture.instance.clone(), destination, &["pack"]).await;
        let directory = fixture
            .instance
            .files(&fixture.data)
            .unwrap()
            .stage()
            .unwrap();
        download_all(&plan, directory.path(), [&Download, &Download])
            .await
            .unwrap();
        let writer = fixture.writer();
        let _hold = writer
            .tasks
            .admit_operation(fixture.instance.game_directory())
            .unwrap();
        let staged = StagedInstall {
            plan,
            directory: Some(directory),
        };
        let (report, _) = writer.commit_install(&fixture.instance, staged).unwrap();
        assert_eq!(report.installed.len(), 1);
        assert_eq!(
            fs::read(folder.path(fixture.instance.directory()).join("pack.zip")).unwrap(),
            b"abc"
        );
    }
    assert!(!fixture.mods().join("pack.zip").exists());
}
