// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::Duration;

use axlauncher_content_index::{ContentIndex, Freshen, Target};
use axlauncher_instance_content::{
    ResolveContext, ResolveProgress,
    file_reads::LocalHash,
    ports::{
        ByHash, CurseForgeCatalog, FingerprintMatches, IconError, IconSource, ModrinthCatalog,
    },
    resolve,
};
use axlauncher_spi::{
    curseforge::{self as cf, File, FileFilters, Mod, Page, PageRequest},
    modrinth::{
        CatalogError, HashAlgorithm, Member, Organization, Project, ProjectKey, ProjectVersions,
        TeamId, UpdateFilters, Version, VersionFilters, VersionId,
    },
};
use axlauncher_storage::DataDir;
use axlauncher_worker::modrinth::DesktopModrinth;
use tokio::{
    runtime::Builder,
    sync::{mpsc, oneshot},
};
use tokio_util::sync::CancellationToken;

use crate::desktop::{
    content_catalog::images::{ProjectImageError, project_image},
    curseforge::DesktopCurseForge,
};

use super::{ContentError, RefreshMode, RemoteCoverage};

// Leave room in the five-second preview budget for the local inventory.
const PREVIEW_CATALOG_BUDGET: Duration = Duration::from_millis(4400);

pub(super) struct ModrinthPort<'a>(pub &'a DesktopModrinth);

impl ModrinthCatalog for ModrinthPort<'_> {
    async fn project_versions(
        &self,
        project: &ProjectKey,
        filters: &VersionFilters,
    ) -> Result<Vec<Version>, CatalogError> {
        self.0
            .list_versions(ProjectVersions {
                project: project.clone(),
                filters: filters.clone(),
            })
            .await
    }

    async fn versions_by_id(&self, ids: &[VersionId]) -> Result<Vec<Version>, CatalogError> {
        self.0.get_versions_batched(ids).await
    }

    async fn versions(&self, hashes: &[String]) -> Result<ByHash<Version>, CatalogError> {
        self.0
            .versions_by_hash_batched(HashAlgorithm::Sha1, hashes)
            .await
    }

    async fn projects(&self, keys: &[ProjectKey]) -> Result<Vec<Project>, CatalogError> {
        self.0.get_projects_batched(keys).await
    }

    async fn teams(&self, ids: &[TeamId]) -> Result<Vec<Vec<Member>>, CatalogError> {
        self.0.teams_batched(ids).await
    }

    async fn organizations(&self, keys: &[ProjectKey]) -> Result<Vec<Organization>, CatalogError> {
        self.0.get_organizations_batched(keys).await
    }

    async fn updates(
        &self,
        hashes: &[String],
        filters: &UpdateFilters,
    ) -> Result<ByHash<Vec<Version>>, CatalogError> {
        self.0
            .all_matching_updates_batched(HashAlgorithm::Sha1, hashes, filters)
            .await
    }
}

impl CurseForgeCatalog for DesktopCurseForge {
    async fn project_files(
        &self,
        mod_id: u32,
        filters: &FileFilters,
        page: PageRequest,
    ) -> Result<Page<File>, cf::CatalogError> {
        self.list_files_filtered(mod_id, page, filters).await
    }

    fn configured(&self) -> bool {
        self.is_configured()
    }
    async fn fingerprints(
        &self,
        fingerprints: &[u32],
    ) -> Result<FingerprintMatches, cf::CatalogError> {
        self.match_fingerprints(fingerprints).await
    }
    async fn projects(&self, ids: &[u32]) -> Result<Vec<Mod>, cf::CatalogError> {
        self.get_mods(ids).await
    }
    async fn files(&self, ids: &[u32]) -> Result<Vec<File>, cf::CatalogError> {
        self.get_files(ids).await
    }
}

pub(super) struct ProjectImages;

impl IconSource for ProjectImages {
    async fn icon(&self, url: &str) -> Result<Vec<u8>, IconError> {
        match project_image(url.to_owned()).await {
            Ok(bytes) => Ok(bytes),
            Err(error)
                if error.retry_delay().is_none()
                    && !matches!(error, ProjectImageError::Internal(_)) =>
            {
                Err(IconError::Refused)
            }
            Err(_) => Err(IconError::Unavailable),
        }
    }
}

pub(super) fn start_desktop(
    data: DataDir,
    hashes: mpsc::UnboundedReceiver<LocalHash>,
    progress: mpsc::UnboundedSender<ResolveProgress>,
    mode: RefreshMode,
    target: Option<Target>,
    stop: CancellationToken,
    preview: bool,
) -> oneshot::Receiver<RemoteCoverage> {
    spawn_remote(RemoteCoverage::Offline, move || async move {
        let resolve = resolve_desktop(data, hashes, progress, mode, target, stop, preview);
        if preview {
            tokio::time::timeout(PREVIEW_CATALOG_BUDGET, resolve)
                .await
                .unwrap_or(RemoteCoverage::TimedOut)
        } else {
            resolve.await
        }
    })
}

pub(super) async fn on_remote<R: Send + 'static, F: Future<Output = Result<R, ContentError>>>(
    work: impl FnOnce() -> F + Send + 'static,
) -> Result<R, ContentError> {
    spawn_remote(Err(ContentError::Runtime), work)
        .await
        .map_err(|_| ContentError::Runtime)?
}

pub(super) fn spawn_remote<R: Send + 'static, F: Future<Output = R>>(
    unavailable: R,
    work: impl FnOnce() -> F + Send + 'static,
) -> oneshot::Receiver<R> {
    let (finish, outcome) = oneshot::channel();
    // Worker adapter futures borrow the worker pipe and are confined to this thread.
    if let Err(error) = std::thread::Builder::new()
        .name("axlauncher-content-remote".into())
        .spawn(move || run_remote(finish, unavailable, work))
    {
        tracing::warn!(%error, "could not start content remote thread");
    }
    outcome
}

fn run_remote<R, F: Future<Output = R>>(
    mut finish: oneshot::Sender<R>,
    unavailable: R,
    work: impl FnOnce() -> F,
) {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build();
    let runtime = match runtime {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::warn!(%error, "could not start content remote runtime");
            if finish.send(unavailable).is_err() {
                tracing::trace!("content remote receiver closed");
            }
            return;
        }
    };
    let result = runtime.block_on(async {
        tokio::select! {
            biased;
            () = finish.closed() => None,
            result = work() => Some(result),
        }
    });
    if let Some(result) = result
        && finish.send(result).is_err()
    {
        tracing::trace!("content remote receiver closed");
    }
}

async fn resolve_desktop(
    data: DataDir,
    hashes: mpsc::UnboundedReceiver<LocalHash>,
    progress: mpsc::UnboundedSender<ResolveProgress>,
    mode: RefreshMode,
    target: Option<Target>,
    stop: CancellationToken,
    preview: bool,
) -> RemoteCoverage {
    let index = ContentIndex::new(&data);
    let Ok(catalog) = DesktopModrinth::new(data) else {
        return RemoteCoverage::Offline;
    };
    let _lease = catalog.hold();
    let mode = match mode {
        RefreshMode::Normal => Freshen::Expired,
        RefreshMode::Revalidate => Freshen::All,
    };
    let context = ResolveContext {
        catalog: &ModrinthPort(&catalog),
        forge: Some(&DesktopCurseForge),
        icons: &ProjectImages,
        progress: &progress,
        mode,
        target: target.as_ref(),
        stop: &stop,
        include_icons: !preview,
    };
    resolve(index, hashes, context).await
}

pub(super) async fn identify_archives(
    data: &DataDir,
    modern: Option<&ModrinthPort<'_>>,
    hashes: Vec<LocalHash>,
) -> Result<(), ContentError> {
    let catalog = modern.ok_or_else(|| {
        ContentError::Plan("could not identify installed content through Modrinth".into())
    })?;
    let (send, receive) = mpsc::unbounded_channel();
    for hash in hashes {
        send.send(hash).map_err(|_| ContentError::Runtime)?;
    }
    drop(send);
    let (progress, _updates) = mpsc::unbounded_channel();
    let forge = DesktopCurseForge
        .is_configured()
        .then_some(&DesktopCurseForge);
    let coverage = resolve(
        ContentIndex::new(data),
        receive,
        ResolveContext {
            catalog,
            forge,
            icons: &ProjectImages,
            progress: &progress,
            mode: Freshen::Expired,
            target: None,
            stop: &CancellationToken::new(),
            include_icons: false,
        },
    )
    .await;
    match coverage {
        RemoteCoverage::Complete | RemoteCoverage::Modrinth => Ok(()),
        other => Err(ContentError::Plan(format!(
            "could not identify installed content: {other:?}"
        ))),
    }
}
