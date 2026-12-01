// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{ContentIndex, Freshen, Target};
use axlauncher_instance_content::{
    ResolveContext,
    file_reads::LocalHash,
    ports::{
        ByHash, CurseForgeCatalog, FingerprintMatches, IconError, IconSource, ModrinthCatalog,
    },
    resolve,
};
use axlauncher_spi::{
    curseforge::{self as cf, File, Mod},
    modrinth::{
        CatalogError, HashAlgorithm, Member, Organization, Project, ProjectKey, TeamId,
        UpdateFilters, Version,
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
    curseforge::DesktopCurseForge,
    project_images::{ProjectImageError, project_image},
};

use super::{RefreshMode, RemoteCoverage};

pub(super) struct ModrinthPort<'a>(pub &'a DesktopModrinth);

impl ModrinthCatalog for ModrinthPort<'_> {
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
    progress: mpsc::UnboundedSender<usize>,
    mode: RefreshMode,
    target: Option<Target>,
    stop: CancellationToken,
) -> oneshot::Receiver<RemoteCoverage> {
    let (finish, outcome) = oneshot::channel();
    // Worker adapter futures borrow the worker pipe and are confined to this thread.
    let _ = std::thread::Builder::new()
        .name("axlauncher-content-remote".into())
        .spawn(move || {
            let coverage = Builder::new_current_thread()
                .enable_all()
                .max_blocking_threads(1)
                .build()
                .map_or(RemoteCoverage::Offline, |runtime| {
                    runtime.block_on(resolve_desktop(data, hashes, progress, mode, target, stop))
                });
            let _ = finish.send(coverage);
        });
    outcome
}

async fn resolve_desktop(
    data: DataDir,
    hashes: mpsc::UnboundedReceiver<LocalHash>,
    progress: mpsc::UnboundedSender<usize>,
    mode: RefreshMode,
    target: Option<Target>,
    stop: CancellationToken,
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
    };
    resolve(index, hashes, context).await
}
