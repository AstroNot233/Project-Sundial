// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Install and launch actions for profiles shown in the panel.

use axlauncher_core::desktop::settings::SettingsSnapshot;
use std::path::Path;

use axlauncher_core::desktop::bootstrap::DataRoot;
use axlauncher_core::desktop::{
    installation::{InstallOutcome, InstallState, InstallTarget, InstallTerminal},
    instance_model::Instance,
    launching::{LaunchFailureKind, LaunchOutcome, LaunchState, LaunchTerminal},
};
use axlauncher_ui::{AsyncApp, Context, WeakEntity};

use crate::installations::{self, InstallDestination, InstallObservation, Installation};
use crate::launches::{self, Launch};

use super::{InstanceOperation, RootView};

impl RootView {
    pub(super) fn install_profile(&mut self, directory: &Path, cx: &mut Context<'_, Self>) {
        let Some(entry) = self.instances.find(directory) else {
            return;
        };
        if entry.profile_id().is_none() {
            self.repair_instance(directory, cx);
        } else {
            self.install_game(entry.clone(), cx);
        }
    }

    /// A vanilla profile installs its Minecraft version; a loader profile
    /// acquires that version first, resolves the loader's profile, and
    /// prepares the files the loader's document names.
    fn install_game(&mut self, entry: Instance, cx: &mut Context<'_, Self>) {
        let directory = entry.location().directory();
        if self
            .instance_operations
            .is(directory, InstanceOperation::Install)
            || self.instance_folder_is_busy(directory)
        {
            return;
        }
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let game_root = paths.game_root();
        let Some(game) = entry.game() else {
            return;
        };
        let Some(target) = InstallTarget::for_profile(&entry) else {
            self.show_operation_error(format!(
                "Loader {} is not available in this build yet.",
                game.loader().map_or("", |loader| loader.kind())
            ));
            cx.notify();
            return;
        };
        let key = target.key();
        if self.install_in_progress(game_root, &key, &entry) {
            return;
        }
        self.start_installation(
            paths,
            InstallDestination::Workspace(directory.to_path_buf()),
            target,
            game.base().unwrap_or(entry.name()),
            cx,
        );
    }

    fn repair_instance(&mut self, directory: &Path, cx: &mut Context<'_, Self>) {
        if self.instance_files_busy(directory) {
            return;
        }
        let Some((paths, entry)) = self
            .paths
            .clone()
            .zip(self.instances.find(directory).cloned())
        else {
            return;
        };
        let Some(target) = InstallTarget::for_instance(&entry) else {
            return;
        };
        let label = entry.name().to_owned();
        self.start_installation(
            paths,
            InstallDestination::Minecraft(Box::new(entry)),
            target,
            &label,
            cx,
        );
    }

    fn start_installation(
        &mut self,
        paths: DataRoot,
        destination: InstallDestination,
        target: InstallTarget,
        version: &str,
        cx: &mut Context<'_, Self>,
    ) {
        let directory = destination.directory().to_path_buf();
        let game_root = destination.tree(&paths).to_path_buf();
        let key = target.key();
        let observation = self.observe_installation(&directory, &game_root, &key);
        let options = SettingsSnapshot::download_options(self.settings.as_ref());
        let job = match installations::start(paths, destination, target, options, observation, cx) {
            Ok(job) => job,
            Err(error) => {
                self.show_operation_error(error.to_string());
                cx.notify();
                return;
            }
        };
        self.instance_operations
            .begin(directory.to_owned(), InstanceOperation::Install);
        self.sync_content_busy(cx);
        self.activity
            .info(format!("Installing {version} in {}", game_root.display()));
        self.set_installation(
            &game_root,
            &key,
            Installation::Running(InstallState::Preparing),
            cx,
        );
        self.install_watchers.retain(|_, task| !task.is_ready());
        let watcher = cx.spawn(async move |view, cx| {
            let _ = Self::watch_installation(job, view, cx).await;
        });
        self.install_watchers.insert(directory, watcher);
    }

    fn observe_installation(
        &self,
        directory: &Path,
        game_root: &Path,
        key: &str,
    ) -> InstallObservation {
        let instance = self.instances.find(directory).map(Instance::id);
        let retry = matches!(
            self.installation(game_root, key),
            Some(Installation::Failed(_))
        );
        InstallObservation::new(self.events.clone(), instance, retry)
    }

    /// Follows a started install until it settles, reporting as the row expects.
    async fn watch_installation(
        job: installations::InstallationJob,
        view: WeakEntity<Self>,
        cx: &mut AsyncApp,
    ) -> Option<()> {
        let installations::InstallationJob {
            key,
            directory,
            is_loader,
            paths,
            game_root,
            mut updates,
            terminal: (_registration, mut terminal),
        } = job;
        loop {
            tokio::select! {
                changed = updates.changed() => {
                    if !changed {
                        return None;
                    }
                    let Some(event) = updates.latest() else {
                        continue;
                    };
                    Self::show_installation_progress(
                        &view,
                        &game_root,
                        &key,
                        event.payload().state,
                        cx,
                    )?;
                }
                terminal = terminal.recv() => {
                    let terminal = terminal.expect("live install completion subscription");
                    if let Some(event) = updates.try_latest() {
                        Self::show_installation_progress(
                            &view,
                            &game_root,
                            &key,
                            event.payload().state,
                            cx,
                        )?;
                    }
                    return view.update(cx, |view, cx| {
                        view.finish_installation(
                            &paths,
                            (&directory, &game_root, &key),
                            is_loader,
                            terminal.payload(),
                            cx,
                        )
                    }).ok();
                }
            }
        }
    }

    fn show_installation_progress(
        view: &WeakEntity<Self>,
        game_root: &Path,
        key: &str,
        state: InstallState,
        cx: &mut AsyncApp,
    ) -> Option<()> {
        view.update(cx, |view, cx| {
            view.set_installation(game_root, key, Installation::Running(state), cx)
        })
        .ok()
    }

    /// Whether this profile already has an install the button must not repeat.
    ///
    /// Complete describes the shared slot, not this profile: a second profile
    /// that names the same game and loader and has written no version id of its
    /// own still needs to run. It is the only action that would produce one.
    fn install_in_progress(&self, game_root: &Path, key: &str, entry: &Instance) -> bool {
        match self.installation(game_root, key) {
            Some(Installation::Running(_)) => true,
            Some(Installation::Complete) => InstallTarget::profile_version_recorded(entry),
            Some(Installation::Failed(_)) | None => false,
        }
    }

    fn finish_installation(
        &mut self,
        paths: &DataRoot,
        (directory, game_root, key): (&Path, &Path, &str),
        recorded_profile: bool,
        terminal: &InstallTerminal,
        cx: &mut Context<'_, Self>,
    ) {
        self.instance_operations
            .finish(directory, InstanceOperation::Install);
        self.sync_content_busy(cx);
        let installation = match terminal.outcome() {
            InstallOutcome::Ready => {
                let version = terminal
                    .version()
                    .map(|version| format!(" as {version}"))
                    .unwrap_or_default();
                self.activity
                    .success(format!("{} installed{version}", directory.display()));
                Installation::Complete
            }
            InstallOutcome::Failed => Installation::Failed(
                terminal
                    .reason()
                    .unwrap_or("The installation failed.")
                    .to_owned(),
            ),
            InstallOutcome::Canceled => Installation::Failed(
                terminal
                    .reason()
                    .unwrap_or("The installation was cancelled.")
                    .to_owned(),
            ),
        };
        if recorded_profile
            && self
                .paths
                .as_ref()
                .is_some_and(|current| current.workspace() == paths.workspace())
        {
            self.check_instance_directories(cx);
            #[cfg(feature = "dev-tools")]
            self.invalidate_inspection();
        }
        self.set_installation(game_root, key, installation, cx);
    }

    fn installation(&self, root: &Path, version: &str) -> Option<&Installation> {
        self.installations.get(root)?.get(version)
    }

    pub(crate) fn set_installation(
        &mut self,
        root: &Path,
        version: &str,
        installation: Installation,
        cx: &mut Context<'_, Self>,
    ) {
        match &installation {
            Installation::Complete => self
                .activity
                .success(format!("{version} ready in {}", root.display())),
            Installation::Failed(error) => self.activity.error(format!(
                "Installing {version} in {} failed: {error}",
                root.display()
            )),
            Installation::Running(_) => (),
        }
        self.installations
            .entry(root.to_path_buf())
            .or_default()
            .insert(version.to_owned(), installation);
        cx.notify();
    }

    pub(crate) fn launch(&mut self, directory: &Path, cx: &mut Context<'_, Self>) {
        if self
            .instance_operations
            .is(directory, InstanceOperation::Install)
            || self.instance_folder_is_busy(directory)
            || self.account_selection_pending(cx)
        {
            return;
        }
        let Some(entry) = self.instances.find(directory) else {
            return;
        };
        if self.java_write_pending(entry, cx) {
            return;
        }
        let Some(job) = self.launch_job(entry, self.player_name(cx)) else {
            return;
        };
        // The install is tracked under the key the row uses, not under the
        // version id a launch asks for: for a loader profile those differ, and
        // launching while its install rewrites the game files must be blocked.
        let installing = InstallTarget::for_profile(entry)
            .map(|target| target.key())
            .is_some_and(|key| {
                matches!(
                    self.installation(job.game_root(), &key),
                    Some(Installation::Running(_))
                )
            });
        if self
            .launches
            .get(directory)
            .is_some_and(|(_, launch)| launch.is_active())
            || installing
        {
            return;
        }
        let player = self.accounts.read(cx).player(cx);
        self.set_launch(directory, job.version_id(), Launch::Starting, cx);
        let options = SettingsSnapshot::download_options(self.settings.as_ref());
        let version = job.version_id().to_owned();
        let launch = match launches::start(
            job,
            directory.to_path_buf(),
            player,
            options,
            &self.events,
            cx,
        ) {
            Ok(launch) => launch,
            Err(error) => {
                self.set_launch(directory, &version, Launch::Failed(error.to_string()), cx);
                return;
            }
        };
        self.launch_watchers.retain(|_, task| !task.is_ready());
        let watcher = cx.spawn(async move |view, cx| Self::watch_launch(launch, view, cx).await);
        self.launch_watchers.insert(directory.to_owned(), watcher);
    }

    /// Follows a started launch until it settles, reporting as the row expects.
    async fn watch_launch(launch: launches::LaunchTask, view: WeakEntity<Self>, cx: &mut AsyncApp) {
        let status = |state| match state {
            LaunchState::Requested | LaunchState::Prepared | LaunchState::Starting => {
                Launch::Starting
            }
            LaunchState::Running => Launch::Running,
        };

        let launches::LaunchTask {
            game_root,
            directory,
            version,
            mut updates,
            terminal: (_terminal_registration, mut terminal),
        } = launch;
        loop {
            tokio::select! {
                changed = updates.changed() => {
                    if !changed {
                        return;
                    }
                    let Some(event) = updates.latest() else {
                        continue;
                    };
                    let launch = status(event.payload().state);
                    if view
                        .update(cx, |view, cx| {
                            view.set_launch(&directory, &version, launch, cx)
                        })
                        .is_err()
                    {
                        return;
                    }
                }
                event = terminal.recv() => {
                    let Some(event) = event else {
                        return;
                    };
                    if let Some(event) = updates.try_latest() {
                        let _ = view.update(cx, |view, cx| {
                            view.set_launch(
                                &directory,
                                &version,
                                status(event.payload().state),
                                cx,
                            )
                        });
                    }
                    let _ = view.update(cx, |view, cx| {
                        view.apply_launch_terminal(&game_root, &directory, &version, event, cx)
                    });
                    return;
                }
            }
        }
    }

    fn apply_launch_terminal(
        &mut self,
        root: &Path,
        directory: &Path,
        version: &str,
        terminal: axlauncher_core::desktop::events::EventView<LaunchTerminal>,
        cx: &mut Context<'_, Self>,
    ) {
        let launch = match terminal.payload().outcome() {
            LaunchOutcome::Exited => Launch::Exited,
            LaunchOutcome::Canceled => Launch::Canceled,
            LaunchOutcome::Failed(LaunchFailureKind::NeedsInstall) => {
                self.clear_completed_installation(root, directory);
                Launch::NeedsInstall(
                    terminal
                        .payload()
                        .reason()
                        .unwrap_or("Install game files to continue.")
                        .to_owned(),
                )
            }
            LaunchOutcome::Failed(LaunchFailureKind::JavaRequired(required)) => {
                Launch::Failed(format!(
                    "Java {required} is required. Add a Java {required} installation or install the managed runtime."
                ))
            }
            LaunchOutcome::Failed(_) => Launch::Failed(
                terminal
                    .payload()
                    .reason()
                    .unwrap_or("The game could not start.")
                    .to_owned(),
            ),
        };
        self.set_launch(directory, version, launch, cx);
    }

    pub(crate) fn set_launch(
        &mut self,
        directory: &Path,
        version: &str,
        launch: Launch,
        cx: &mut Context<'_, Self>,
    ) {
        #[cfg(feature = "dev-tools")]
        self.activity.record_launch(directory, version, &launch);
        self.launches
            .insert(directory.to_path_buf(), (version.to_owned(), launch));
        self.sync_content_busy(cx);
        cx.notify();
    }

    /// Forgets a completed install for the profile at `directory`, so a launch
    /// that found files missing offers Install again.
    pub(crate) fn clear_completed_installation(&mut self, root: &Path, directory: &Path) {
        let Some(key) = self
            .instances
            .find(directory)
            .and_then(InstallTarget::for_instance)
            .map(|target| target.key())
        else {
            return;
        };
        if let Some(states) = self.installations.get_mut(root)
            && matches!(states.get(&key), Some(Installation::Complete))
        {
            states.remove(&key);
        }
    }
}
