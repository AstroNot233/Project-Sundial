// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};

use axlauncher_download_spi::FileDownloader;
use axlauncher_launch::{SystemJava, Target, Version, chain};
use axlauncher_spi::{LoaderKind, LoaderProfile, LoaderRequest, LoaderResolution, ModLoader};
use axlauncher_storage::{
    GameDir, ManagedFile, VersionPath, processor_marker::ProcessorMarker, write_atomic,
};

use crate::{
    loader,
    prepare::{Placement, prepare_reporting},
    processors::{self, ProcessorSource},
    vanilla,
};

use super::{Install, MinecraftInstall, Target as InstallTarget, ensure_complete};

impl<D: FileDownloader> Install<'_, D> {
    pub(super) async fn minecraft(
        &self,
        install: MinecraftInstall,
        target: &InstallTarget,
        java: &SystemJava,
    ) -> Result<String, String> {
        let tree = install.tree(&self.data);
        let name = install.name();
        axlauncher_install::vanilla::check_id(name)?;
        if let Some(directory) = install.repair_directory() {
            return self
                .repair_minecraft(&tree, name, directory, target, java)
                .await;
        }
        let stage = install
            .staging()
            .ok_or("The Minecraft request has no staging directory.")?;
        let parent = ManagedFile::MinecraftStaging.path(tree.root());
        if stage.parent() != Some(&parent) {
            return Err("The Minecraft staging directory does not match the target.".into());
        }
        let directory = ManagedFile::MinecraftStagedFolder(name).path(stage);
        let client = ManagedFile::MinecraftStagedClient(name).path(stage);
        let placement = Placement {
            tree: &tree,
            directory: &directory,
            staged_client: Some(&client),
        };
        let version = self
            .cancellable(self.prepare_minecraft(stage, name, placement, target, java))
            .await?;
        if version.processors.is_empty() {
            self.ensure_java(target.game_version(), &version, java)
                .await?;
        } else {
            self.minecraft_processors(&tree, target.game_version(), &version, &client, java)
                .await?;
        }
        Ok(name.to_owned())
    }

    async fn prepare_minecraft(
        &self,
        stage: &Path,
        name: &str,
        placement: Placement<'_>,
        target: &InstallTarget,
        java: &SystemJava,
    ) -> Result<Version, String> {
        self.host
            .progress(axlauncher_install::prepare::Progress::Version);
        let ((mut version, document), profile) =
            self.staged_inputs(placement.tree, target, java).await?;
        write_input(ManagedFile::MinecraftVanillaInput.path(stage), &document)?;
        if let Some(profile) = profile {
            let document = loader::axolotl_document(&profile).map_err(|error| error.to_string())?;
            let installed: Version =
                serde_json::from_slice(&document).map_err(|error| error.to_string())?;
            write_loader_files(placement.tree, &profile)?;
            write_input(
                ManagedFile::MinecraftLoaderInput.path(stage),
                &profile.document,
            )?;
            version = merge_native_inputs(version, installed);
        }
        version.id = name.to_owned();
        version.jar = Some(name.to_owned());
        self.prepare_version(placement, &version).await?;
        Ok(version)
    }

    async fn staged_inputs(
        &self,
        tree: &GameDir,
        target: &InstallTarget,
        java: &SystemJava,
    ) -> Result<((Version, Vec<u8>), Option<LoaderProfile>), String> {
        let vanilla = vanilla::fetch_version(&self.network, target.game_version());
        let Some((kind, build)) = target.loader() else {
            return Ok((vanilla.await?, None));
        };
        let provider = axlauncher_loader::provider(self.network.clone(), kind)
            .map_err(|error| error.to_string())?;
        let request = loader_request(target.game_version(), build);
        let resolve = async {
            provider
                .resolve(request.clone())
                .await
                .map_err(|error| error.to_string())
        };
        let (vanilla, resolution) = tokio::try_join!(vanilla, resolve)?;
        self.host
            .progress(axlauncher_install::prepare::Progress::Loader);
        let profile = self
            .loader_profile(tree, &provider, request, resolution, java)
            .await?;
        Ok((vanilla, Some(profile)))
    }

    async fn prepare_version(
        &self,
        placement: Placement<'_>,
        version: &Version,
    ) -> Result<(), String> {
        let prepared = prepare_reporting(
            &self.network,
            &self.host,
            placement,
            version,
            &Target::host(),
            self.concurrency,
            |progress| self.host.progress(progress),
        )
        .await
        .map_err(|error| error.to_string())?;
        ensure_complete(&prepared)
    }

    async fn minecraft_loader(
        &self,
        tree: &GameDir,
        kind: LoaderKind,
        base: &str,
        build: Option<&str>,
        java: &SystemJava,
    ) -> Result<LoaderProfile, String> {
        self.host
            .progress(axlauncher_install::prepare::Progress::Loader);
        let provider = axlauncher_loader::provider(self.network.clone(), kind)
            .map_err(|error| error.to_string())?;
        if let Some(build) = build
            && let Ok(Some(profile)) = axlauncher_install::processors::InstallerCache::new(tree)
                .load(
                    base,
                    &provider,
                    &axlauncher_loader::installer_candidates(kind, base, build),
                )
        {
            return Ok(profile);
        }
        let request = loader_request(base, build);
        let resolution = provider
            .resolve(request.clone())
            .await
            .map_err(|error| error.to_string())?;
        self.loader_profile(tree, &provider, request, resolution, java)
            .await
    }

    async fn loader_profile(
        &self,
        tree: &GameDir,
        provider: &impl ModLoader,
        request: LoaderRequest,
        resolution: LoaderResolution,
        java: &SystemJava,
    ) -> Result<LoaderProfile, String> {
        let operation = loader::InstallRequest {
            network: &self.network,
            downloader: &self.host,
            loader: provider,
            java,
            game_root: tree,
            request,
            target: &Target::host(),
            concurrency: self.concurrency,
        };
        operation
            .profile(resolution)
            .await
            .map_err(|error| self.host.loader_error(error))
    }

    async fn minecraft_processors(
        &self,
        tree: &GameDir,
        base: &str,
        version: &Version,
        client: &Path,
        java: &SystemJava,
    ) -> Result<(), String> {
        let executable = match loader::processor_java(java, version) {
            Ok(path) => path,
            Err(loader::LoaderInstallError::Java { required }) => {
                let refreshed = self.provision(required).await?;
                loader::processor_java(&refreshed, version).map_err(|error| error.to_string())?
            }
            Err(error) => return Err(error.to_string()),
        };
        self.host
            .progress(axlauncher_install::prepare::Progress::Processors);
        let source = ProcessorSource {
            minecraft: base,
            client: Some(client),
        };
        processors::run(
            &executable,
            tree,
            source,
            version,
            &Target::host(),
            true,
            self.cancel,
        )
        .await
        .map_err(|error| self.processor_error(error))
    }

    fn processor_error(&self, error: axlauncher_install::processors::ProcessorError) -> String {
        if matches!(
            error,
            axlauncher_install::processors::ProcessorError::Cancelled
        ) {
            self.host.cancelled();
        }
        error.to_string()
    }
}

fn merge_native_inputs(vanilla: Version, mut loader: Version) -> Version {
    clear_empty_loader_sections(&mut loader);
    chain::merge(vanilla, loader)
}

#[axlauncher_attributes::compat(
    reason = "Ignore empty logging and downloads objects emitted by third-party loader profiles",
    remove_when = "Supported loader profiles omit unused logging and downloads fields instead of emitting empty objects"
)]
fn clear_empty_loader_sections(loader: &mut Version) {
    if loader
        .logging
        .as_ref()
        .is_some_and(|logging| logging.client.is_none())
    {
        loader.logging = None;
    }
    if loader
        .downloads
        .as_ref()
        .is_some_and(|downloads| downloads.client.is_none())
    {
        loader.downloads = None;
    }
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/owners/installation/install_runtime/src/session/minecraft.rs"]
mod tests;

impl<D: FileDownloader> Install<'_, D> {
    async fn repair_minecraft(
        &self,
        tree: &GameDir,
        name: &str,
        directory: &Path,
        target: &InstallTarget,
        java: &SystemJava,
    ) -> Result<String, String> {
        let document = tree.version_path(name, VersionPath::Document);
        if directory != tree.root() && document.parent() != Some(directory) {
            return Err("The repair directory does not belong to this Minecraft version.".into());
        }
        let placement = Placement {
            tree,
            directory,
            staged_client: None,
        };
        let version = self
            .cancellable(self.prepare_repair(name, placement, target, java))
            .await?;
        let marker = ProcessorMarker::for_version(tree, name);
        if version.processors.is_empty() {
            self.ensure_java(name, &version, java).await?;
        } else {
            marker.begin().map_err(|error| error.to_string())?;
            let client = tree.version_path(version.jar_id(), VersionPath::ClientJar);
            self.minecraft_processors(tree, target.game_version(), &version, &client, java)
                .await?;
        }
        axlauncher_install::prepare::check_local_files(tree, directory, &version, &Target::host())?;
        if !version.processors.is_empty() {
            marker.complete().map_err(|error| error.to_string())?;
        }
        Ok(name.to_owned())
    }

    async fn prepare_repair(
        &self,
        name: &str,
        placement: Placement<'_>,
        target: &InstallTarget,
        java: &SystemJava,
    ) -> Result<Version, String> {
        let tree = placement.tree;
        if let Err(chain::ChainError::Document {
            source: axlauncher_launch::version::VersionError::Read { path, source },
        }) = chain::load_resolved(tree, name)
            && source.kind() == std::io::ErrorKind::NotFound
            && name != target.game_version()
            && path == tree.version_path(target.game_version(), VersionPath::Document)
        {
            self.host
                .progress(axlauncher_install::prepare::Progress::Version);
            vanilla::ensure_version(&self.network, tree, target.game_version()).await?;
        }
        let mut version = chain::load_resolved(tree, name).map_err(|error| error.to_string())?;
        if let Some((kind, build)) = target.loader()
            && matches!(kind, LoaderKind::Forge | LoaderKind::NeoForge)
        {
            let profile = self
                .minecraft_loader(tree, kind, target.game_version(), build, java)
                .await?;
            let bytes = loader::axolotl_document(&profile).map_err(|error| error.to_string())?;
            let installer: Version =
                serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
            write_loader_files(tree, &profile)?;
            version.processors = installer.processors;
            version.data.extend(installer.data);
            version.libraries.extend(installer.libraries);
        }
        self.prepare_version(placement, &version).await?;
        Ok(version)
    }
}

fn loader_request(base: &str, build: Option<&str>) -> LoaderRequest {
    LoaderRequest {
        game_version: base.to_owned(),
        loader_version: build.map(str::to_owned),
    }
}

fn write_loader_files(
    tree: &GameDir,
    profile: &axlauncher_spi::LoaderProfile,
) -> Result<(), String> {
    let files = loader::embedded_paths(profile).map_err(|error| error.to_string())?;
    loader::write_embedded(tree, files).map_err(|error| error.to_string())
}

fn write_input(path: PathBuf, document: &[u8]) -> Result<(), String> {
    write_atomic(&path, document)
        .map_err(|error| format!("Cannot write {}: {error}", path.display()))
}
