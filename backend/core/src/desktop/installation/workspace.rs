// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;

use axlauncher_state::profile::{Game, Profile, StagedProfile};

use crate::desktop::instances::{
    CommitSelection, DesktopInstances, InstanceChange, InstanceCreation,
};

use super::{DataPath, InstallPurpose, InstallRequest, Instance, InstanceId, begin_publish};

impl InstallRequest {
    /// Installs the game selected by a discovered workspace profile.
    pub(in crate::desktop) fn install_profile(self, instance: &Instance) -> Result<String, String> {
        let profile = instance.profile().ok_or("Expected a workspace profile.")?;
        let directory = instance.location().directory();
        let data = self.data.clone();
        let instances = DesktopInstances::new(data.clone(), &self.events);
        self.with_instance(Some(instance.id())).run(
            InstallPurpose::Profile,
            drop,
            Ok,
            |installed, stages| {
                let version = installed?;
                let commit = instances
                    .begin_change(CommitSelection::Preserve)
                    .map_err(|error| error.to_string())?;
                begin_publish(stages)?;
                axlauncher_install::prepare::prepare_instance_assets(
                    data.game(),
                    directory,
                    &version,
                )?;
                axlauncher_state::profile::mark_installed_if_current(directory, profile, &version)
                    .map_err(|error| error.to_string())?;
                commit.publish(Some(instance.id()), InstanceChange::Installed);
                Ok(version)
            },
        )
    }

    /// Installs a workspace instance before making its profile discoverable.
    pub fn install_new_workspace(self, name: &str) -> Result<PathBuf, String> {
        if !axlauncher_domain::is_visible_instance_name(name.trim()) {
            return self.reject_new_instance("Instance name must be visible text.".into());
        }
        let target = &self.target.0;
        let mut game = Game::new(target.game_version());
        if let Some((loader, build)) = target.loader() {
            game = game.with_loader(loader.as_str(), build.map(str::to_owned));
        }
        let profile = Profile::new(name.trim(), Some(game));
        let instance = InstanceId::from_profile(profile.id());
        let data = self.data.clone();
        let instances = DesktopInstances::new(data.clone(), &self.events);
        self.with_instance(instance).run(
            InstallPurpose::NewInstance,
            drop,
            Ok,
            |installed, stages| {
                let version = installed?;
                let stage = StagedProfile::new(data.path(DataPath::Profiles))
                    .map_err(|error| error.to_string())?;
                axlauncher_install::prepare::prepare_instance_assets(
                    data.game(),
                    stage.directory(),
                    &version,
                )?;
                let commit = instances
                    .begin_change(CommitSelection::MayChange)
                    .map_err(|error| error.to_string())?;
                begin_publish(stages)?;
                let directory = stage
                    .publish_installed(profile, &version, None)
                    .map_err(|error| error.to_string())?;
                commit.publish(instance, InstanceChange::Created(InstanceCreation::New));
                Ok(directory)
            },
        )
    }
}
