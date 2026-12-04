// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::install::prepare::Prepared;
use axlauncher_core::launch::{SystemJava, Target};
use axlauncher_core::loader::provider;
use axlauncher_core::network::ReqwestNetwork;
use axlauncher_core::spi::{LoaderRequest, ModLoader};
use axlauncher_core::storage::{DataDir, DataPath, GameDir};
use axlauncher_download_engine::Direct;
use axlauncher_install_runtime::{loader, runtime, vanilla};
use axlauncher_modpack::GameRequirements;

use crate::Result;

pub(super) async fn prepare(
    network: &ReqwestNetwork,
    data: &DataDir,
    root: &GameDir,
    game: &GameRequirements,
    target: &Target,
) -> Result<String> {
    let minecraft = game.minecraft();
    let Some((kind, build)) = game.loader() else {
        complete(
            vanilla::install(
                network,
                &Direct(network),
                root,
                minecraft,
                target,
                0,
                |_| {},
            )
            .await?,
        )?;
        return Ok(minecraft.into());
    };
    let request = LoaderRequest {
        game_version: minecraft.into(),
        loader_version: Some(build.into()),
    };
    let base = LoaderInstall {
        network,
        data,
        root,
        target,
    };
    let provider = provider(network.clone(), kind)?;
    base.run(&provider, request).await
}

pub(super) fn complete(result: Prepared) -> Result<()> {
    if let Some(error) = result.failures.first() {
        return Err(error.clone().into());
    }
    Ok(())
}

struct LoaderInstall<'a> {
    network: &'a ReqwestNetwork,
    data: &'a DataDir,
    root: &'a GameDir,
    target: &'a Target,
}

impl LoaderInstall<'_> {
    async fn run(&self, provider: &impl ModLoader, request: LoaderRequest) -> Result<String> {
        let java = SystemJava::from_environment()
            .with_runtime_roots(vec![self.data.path(DataPath::JavaVersions).to_owned()]);
        let install = loader::InstallRequest {
            network: self.network,
            downloader: &Direct(self.network),
            loader: provider,
            java: &java,
            game_root: self.root,
            request,
            target: self.target,
            concurrency: 0,
        };
        let report = |_| {};
        let result = match install.install(report).await {
            Err(loader::LoaderInstallError::Java { required }) => {
                runtime::install(
                    self.network,
                    &Direct(self.network),
                    &runtime::LocalRuntimeLock,
                    self.data.path(DataPath::JavaVersions),
                    required,
                    0,
                    report,
                )
                .await?;
                install.install(report).await?
            }
            other => other?,
        };
        complete(result.prepared)?;
        Ok(result.version_id)
    }
}
