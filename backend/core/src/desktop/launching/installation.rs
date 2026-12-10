// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_install::{loader, vanilla};
use axlauncher_launch::Target;
use axlauncher_storage::GameAccess;
use std::fs::File;

use crate::desktop::{
    installation::{InstallRequest, InstallTarget},
    instance_model::Instance,
    settings::DownloadOptions,
};

use super::{LaunchAttempt, LaunchFailure, LaunchJob, LaunchState};

impl LaunchJob {
    pub(super) fn instance_folder(&self) -> &std::path::Path {
        self.instance.location().directory()
    }

    pub(super) fn game_tree(&self) -> &axlauncher_storage::GameDir {
        self.instance.location().tree()
    }

    fn install_request(
        &self,
        options: DownloadOptions,
        events: &super::DesktopEvents,
    ) -> Result<Option<(InstallRequest, Instance)>, LaunchFailure> {
        let Some(target) = InstallTarget::for_instance(&self.instance) else {
            return Ok(None);
        };
        let request = InstallRequest::new(&self.data, target, options, events)
            .map_err(LaunchFailure::Admission)?;
        Ok(Some((request, self.instance.clone())))
    }

    fn apply_installed_version(&mut self, version: String) {
        self.request.version_id = version;
        self.unresolved_version = false;
    }

    pub(super) fn lock_game_for_launch(&self) -> Result<File, LaunchFailure> {
        self.request
            .game_root
            .lock(GameAccess::Launch)
            .map_err(|error| {
                LaunchFailure::Failed(format!("Cannot lock shared game files for launch: {error}"))
            })
    }

    pub(super) fn check_files(&self) -> Result<(), LaunchFailure> {
        if self.unresolved_version {
            return Err(LaunchFailure::NeedsInstall(
                "The instance loader has not been installed.".into(),
            ));
        }
        let game = &self.request.game_root;
        let version = self.version_id();
        let target = Target::host();
        let checked = if self.vanilla {
            vanilla::check_instance_files(game, self.instance_directory(), version, &target)
        } else {
            loader::check_instance_files(game, self.instance_directory(), version, &target)
        };
        checked
            .and_then(|()| match &self.processors {
                Some(processors) => processors.verify(game, version),
                None => Ok(()),
            })
            .map_err(LaunchFailure::NeedsInstall)
    }
}

impl LaunchAttempt {
    pub(super) async fn ensure_installed(
        &mut self,
        options: DownloadOptions,
    ) -> Result<File, LaunchFailure> {
        let lock = self.job.lock_game_for_launch()?;
        let Err(missing) = self.job.check_files() else {
            return Ok(lock);
        };
        drop(lock);
        let Some((request, instance)) = self.job.install_request(options, &self.events)? else {
            return Err(missing);
        };
        let request = request.with_cancellation(self.control.installation.clone());
        self.advance(LaunchState::Installing);
        let installed = tokio::task::spawn_blocking(move || install(request, &instance))
            .await
            .map_err(|error| LaunchFailure::Failed(error.to_string()))?;
        if self.control.installation.is_cancelled()
            || (self.control.is_requested() && installed.is_err())
        {
            return Err(LaunchFailure::Canceled);
        }
        if let Some(version) = installed.map_err(LaunchFailure::Failed)? {
            self.apply_installed_version(version);
        }
        let lock = self.job.lock_game_for_launch()?;
        self.job.check_files()?;
        Ok(lock)
    }

    fn apply_installed_version(&mut self, version: String) {
        if let Some(observation) = self.observation.as_mut() {
            observation.record_installed_version(&version);
        }
        self.job.apply_installed_version(version);
    }
}

fn install(request: InstallRequest, instance: &Instance) -> Result<Option<String>, String> {
    if instance.profile_id().is_some() {
        request.install_profile(instance).map(Some)
    } else {
        request.repair_minecraft(instance, drop).map(|()| None)
    }
}
