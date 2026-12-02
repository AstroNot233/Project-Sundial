// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};

use axlauncher_launch::{SystemJava, Target, Version, chain};
use axlauncher_spi::{LoaderKind, LoaderRequest, ModLoader};
use axlauncher_storage::{GameDir, ManagedFile, write_atomic};
use axlauncher_worker::installation::{MinecraftInstall, Target as InstallTarget};

use crate::{
    loader,
    prepare::{Placement, prepare_reporting},
    processors::{self, ProcessorSource},
    vanilla,
};

use super::{Install, ensure_complete};

impl Install<'_> {
    pub(super) async fn minecraft(
        &self,
        install: MinecraftInstall,
        target: &InstallTarget,
        java: &SystemJava,
    ) -> Result<String, String> {
        let tree = install.tree(&self.data);
        let stage = install.staging();
        let name = install.name();
        let parent = ManagedFile::MinecraftStaging.path(tree.root());
        if axlauncher_install::vanilla::check_id(name).is_err() || stage.parent() != Some(&parent) {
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
            .cancellable(self.prepare_minecraft(&install, placement, target, java))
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
        install: &MinecraftInstall,
        placement: Placement<'_>,
        target: &InstallTarget,
        java: &SystemJava,
    ) -> Result<Version, String> {
        self.relay
            .progress(axlauncher_install::prepare::Progress::Version);
        let base = target.game_version();
        let (mut version, document) = vanilla::fetch_version(&self.network, base).await?;
        write_input(
            ManagedFile::MinecraftVanillaInput.path(install.staging()),
            &document,
        )?;
        if let Some((kind, build)) = target.loader() {
            let profile = self
                .minecraft_loader(placement.tree, kind, base, build, java)
                .await?;
            let document = loader::axolotl_document(&profile).map_err(|error| error.to_string())?;
            let installed: Version =
                serde_json::from_slice(&document).map_err(|error| error.to_string())?;
            loader::write_embedded(
                placement.tree,
                loader::embedded_paths(&profile).map_err(|error| error.to_string())?,
            )
            .map_err(|error| error.to_string())?;
            write_input(
                ManagedFile::MinecraftLoaderInput.path(install.staging()),
                &profile.document,
            )?;
            version = chain::merge(version, installed);
        }
        version.id = install.name().to_owned();
        version.jar = Some(install.name().to_owned());
        let prepared = prepare_reporting(
            &self.network,
            &self.relay,
            placement,
            &version,
            &Target::host(),
            self.concurrency,
            |progress| self.relay.progress(progress),
        )
        .await
        .map_err(|error| error.to_string())?;
        ensure_complete(&prepared)?;
        Ok(version)
    }

    async fn minecraft_loader(
        &self,
        tree: &GameDir,
        kind: LoaderKind,
        base: &str,
        build: Option<&str>,
        java: &SystemJava,
    ) -> Result<axlauncher_spi::LoaderProfile, String> {
        self.relay
            .progress(axlauncher_install::prepare::Progress::Loader);
        let provider = axlauncher_loader::provider(self.network.clone(), kind)
            .map_err(|error| error.to_string())?;
        let request = LoaderRequest {
            game_version: base.to_owned(),
            loader_version: build.map(str::to_owned),
        };
        let resolution = provider
            .resolve(request.clone())
            .await
            .map_err(|error| error.to_string())?;
        let operation = loader::InstallRequest {
            network: &self.network,
            downloader: &self.relay,
            loader: &provider,
            java,
            game_root: tree,
            request,
            target: &Target::host(),
            concurrency: self.concurrency,
        };
        operation
            .profile(resolution)
            .await
            .map_err(|error| self.relay.loader_error(error))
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
        .map_err(|error| {
            if matches!(error, processors::ProcessorError::Cancelled) {
                self.relay.cancelled();
            }
            error.to_string()
        })
    }
}

fn write_input(path: PathBuf, document: &[u8]) -> Result<(), String> {
    write_atomic(&path, document)
        .map_err(|error| format!("Cannot write {}: {error}", path.display()))
}
