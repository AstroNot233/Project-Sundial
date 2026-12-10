// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Runs one installation in process under the caller's locks.
//!
//! The caller supplies the downloader for the current stage, Java
//! registration and a progress sink; this module owns the install order and
//! cancellation.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use axlauncher_download_spi::{DownloadFailure, DownloadJob, ExtraDigest, FileDownloader};
use axlauncher_install::prepare::{Prepared, Progress};
use axlauncher_launch::{Java, JavaMode, SystemJava, Target as Platform, version};
use axlauncher_network::ReqwestNetwork;
use axlauncher_spi::{LoaderKind, LoaderRequest};
use axlauncher_storage::{DataDir, DataPath};
use axlauncher_worker::Cancellation;

use crate::runtime::{LocalRuntimeLock, RuntimeLock};
use crate::{loader, runtime, vanilla};

mod minecraft;
mod request;

pub use request::{Command, JavaPaths, MinecraftInstall, Target, Update};

/// Installs the requested game, loader or Java runtime and returns its version ID.
///
/// The game and workspace locks stay held until every file write and
/// processor tree has finished.
pub async fn install<D: FileDownloader>(
    data: &DataDir,
    mut command: Command,
    downloader: impl FnMut() -> Result<D, String>,
    cancel: Cancellation,
    register: impl FnMut(PathBuf, u32) -> Result<JavaPaths, String>,
    report: impl FnMut(Update),
) -> Result<String, String> {
    let _locks = command.lock(data)?;
    let host = Host {
        downloader: RefCell::new(Box::new(downloader)),
        register: RefCell::new(Box::new(register)),
        report: RefCell::new(Box::new(report)),
    };
    run(data.clone(), command, host, &cancel).await
}

type Downloader<'a, D> = Box<dyn FnMut() -> Result<D, String> + 'a>;
type Register<'a> = Box<dyn FnMut(PathBuf, u32) -> Result<JavaPaths, String> + 'a>;
type Report<'a> = Box<dyn FnMut(Update) + 'a>;

/// The caller's ports for downloads, Java registration and progress.
struct Host<'a, D> {
    downloader: RefCell<Downloader<'a, D>>,
    register: RefCell<Register<'a>>,
    report: RefCell<Report<'a>>,
}

impl<D> Host<'_, D> {
    fn update(&self, update: Update) {
        (self.report.borrow_mut())(update);
    }

    fn progress(&self, progress: Progress) {
        self.update(Update::Progress(progress));
    }

    fn cancelled(&self) {
        self.update(Update::Cancelled);
    }

    fn loader_error(&self, error: loader::LoaderInstallError) -> String {
        if matches!(error, loader::LoaderInstallError::Cancelled) {
            self.cancelled();
        }
        error.to_string()
    }

    fn register(&self, executable: PathBuf, major: u32) -> Result<JavaPaths, String> {
        (self.register.borrow_mut())(executable, major)
    }
}

impl<D: FileDownloader> FileDownloader for Host<'_, D> {
    async fn download(
        &self,
        job: DownloadJob<'_>,
        digest: Option<ExtraDigest>,
    ) -> Result<(), DownloadFailure> {
        let downloader = (self.downloader.borrow_mut())().map_err(DownloadFailure::Other)?;
        downloader.download(job, digest).await
    }
}

impl<D> RuntimeLock for Host<'_, D> {
    type Guard = std::fs::File;

    async fn hold(&self, directory: &Path) -> Result<Self::Guard, runtime::RuntimeError> {
        LocalRuntimeLock.hold(directory).await
    }
}

async fn run<'a, D: FileDownloader>(
    data: DataDir,
    command: Command,
    host: Host<'a, D>,
    cancel: &'a Cancellation,
) -> Result<String, String> {
    let network = ReqwestNetwork::desktop_with_mirrors(command.mirrors, command.dns)
        .map_err(|error| error.to_string())?;
    let target = command.target;
    let install = Install {
        data,
        network,
        host,
        concurrency: command.concurrency,
        cancel,
    };
    let java = install.java(command.java);
    if let Some(major) = command.required_java {
        install
            .ensure_java_major(target.game_version(), major, &java)
            .await?;
        return Ok(target.game_version().to_owned());
    }
    if let Some(stage) = command.minecraft {
        return install.minecraft(stage, &target, &java).await;
    }
    let minecraft = target.game_version();
    match target.loader() {
        Some((kind, version)) => {
            install
                .loader(
                    kind,
                    LoaderRequest {
                        game_version: minecraft.to_owned(),
                        loader_version: version.map(str::to_owned),
                    },
                    &java,
                )
                .await
        }
        None => install.vanilla(minecraft, &java).await,
    }
}

struct Install<'a, D> {
    data: DataDir,
    network: ReqwestNetwork,
    host: Host<'a, D>,
    concurrency: usize,
    cancel: &'a Cancellation,
}

impl<D: FileDownloader> Install<'_, D> {
    fn java(&self, java: JavaPaths) -> SystemJava {
        let (registered, chosen) = java.into_paths();
        SystemJava::for_registered_paths(vec![self.data.path(DataPath::JavaVersions).to_owned()])
            .with_chosen(chosen)
            .with_registered(registered)
    }

    async fn vanilla(&self, id: &str, java: &SystemJava) -> Result<String, String> {
        let prepared = self
            .cancellable(vanilla::install(
                &self.network,
                &self.host,
                self.data.game(),
                id,
                &Platform::host(),
                self.concurrency,
                |progress| self.host.progress(progress),
            ))
            .await?;
        ensure_complete(&prepared)?;
        let document = version::load(self.data.game(), id).map_err(|error| {
            format!("Cannot read the installed Minecraft {id} manifest: {error}")
        })?;
        self.ensure_java(id, &document, java).await?;
        Ok(id.to_owned())
    }

    async fn ensure_java(
        &self,
        id: &str,
        document: &axlauncher_launch::Version,
        java: &SystemJava,
    ) -> Result<(), String> {
        let Some(major) = document.java_version.as_ref().map(|java| java.major) else {
            return Ok(());
        };
        self.ensure_java_major(id, major, java).await
    }

    async fn ensure_java_major(
        &self,
        id: &str,
        major: u32,
        java: &SystemJava,
    ) -> Result<(), String> {
        if java.executable_for(major, JavaMode::Windowed).is_some() {
            return Ok(());
        }
        self.provision(major).await.map(|_| ()).map_err(|error| {
            format!(
                "Minecraft {id} needs Java {major}, and its runtime could not be installed: {error}"
            )
        })
    }

    async fn loader(
        &self,
        kind: LoaderKind,
        request: LoaderRequest,
        java: &SystemJava,
    ) -> Result<String, String> {
        let provider = axlauncher_loader::provider(self.network.clone(), kind)
            .map_err(|error| error.to_string())?;
        let operation = loader::InstallRequest {
            network: &self.network,
            downloader: &self.host,
            loader: &provider,
            java,
            game_root: self.data.game(),
            request,
            target: &Platform::host(),
            concurrency: self.concurrency,
        };
        let report = |progress| self.host.progress(progress);
        let installed = match operation.install_cancellable(self.cancel, report).await {
            Err(loader::LoaderInstallError::Java { required }) => {
                let refreshed = self.provision(required).await?;
                self.host.update(Update::RetryingAfterJava);
                loader::InstallRequest {
                    java: &refreshed,
                    ..operation
                }
                .install_cancellable(self.cancel, report)
                .await
            }
            result => result,
        }
        .map_err(|error| self.host.loader_error(error))?;
        let document =
            axlauncher_launch::chain::load_resolved(self.data.game(), &installed.version_id)
                .map_err(|error| error.to_string())?;
        self.ensure_java(&installed.version_id, &document, java)
            .await?;
        Ok(installed.version_id)
    }

    async fn provision(&self, major: u32) -> Result<SystemJava, String> {
        self.host.progress(Progress::Java);
        self.cancellable(async {
            let ready = runtime::install(
                &self.network,
                &self.host,
                &self.host,
                self.data.path(DataPath::JavaVersions),
                major,
                self.concurrency,
                |stage| self.report_runtime(stage),
            )
            .await
            .map_err(|error| error.to_string())?;
            let refreshed = self.host.register(ready.java, major)?;
            Ok(self.java(refreshed))
        })
        .await
    }

    fn report_runtime(&self, stage: Progress) {
        if let Progress::Downloading { processed, total } = stage {
            self.host
                .progress(Progress::RuntimeFiles { processed, total });
        }
    }

    async fn cancellable<T>(
        &self,
        operation: impl Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        tokio::select! {
            biased;
            () = self.cancel.cancelled() => {
                self.host.cancelled();
                Err("Installation cancelled.".into())
            }
            result = operation => result,
        }
    }
}

fn ensure_complete(prepared: &Prepared) -> Result<(), String> {
    match prepared.failures.first() {
        None => Ok(()),
        Some(first) => Err(format!(
            "Could not prepare {} file(s). {first}",
            prepared.failures.len()
        )),
    }
}
