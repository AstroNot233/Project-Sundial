// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The install service's progress and outcome as seen by the desktop.
//!
//! The module starts the background work and hands the view its progress and
//! result. Presenting them belongs to the panel that owns the row.

use std::path::{Path, PathBuf};

use axlauncher_core::desktop::bootstrap::DataRoot;
use axlauncher_core::desktop::events::{EventView, ReserveError, ScopedSubscription};
use axlauncher_core::desktop::{
    events::DesktopEvents,
    installation::{InstallEvent, InstallRequest, InstallState, InstallTarget, InstallTerminal},
    instance_model::{Instance, InstanceId},
    settings::DownloadOptions,
};
use axlauncher_ui::AppContext;
use tokio::sync::mpsc;

use crate::i18n::tr;

use crate::event_subscriptions::{LatestSubscription, subscribe_event, subscribe_latest};
use crate::installation_progress::state_message;

pub(crate) enum Installation {
    Running(InstallState),
    Complete,
    Failed(String),
}

impl Installation {
    pub(crate) fn message(&self, cx: &axlauncher_ui::App) -> String {
        match self {
            Self::Running(state) => state_message(*state, cx),
            Self::Complete => tr(cx, "install.ready").into(),
            Self::Failed(message) => message.clone(),
        }
    }
}

pub(crate) enum InstallDestination {
    Workspace(PathBuf),
    Minecraft(Box<Instance>),
}

impl InstallDestination {
    pub(crate) fn directory(&self) -> &Path {
        match self {
            Self::Workspace(path) => path,
            Self::Minecraft(instance) => instance.location().directory(),
        }
    }

    pub(crate) fn tree<'a>(&'a self, data: &'a DataRoot) -> &'a Path {
        match self {
            Self::Workspace(_) => data.game_root(),
            Self::Minecraft(instance) => instance.location().game_root(),
        }
    }

    fn run(self, request: InstallRequest) -> Result<Option<String>, String> {
        match self {
            Self::Workspace(path) => request.install(&path),
            Self::Minecraft(instance) => request.repair_minecraft(&instance, |_| {}).map(|()| None),
        }
    }
}

pub(crate) fn start(
    paths: DataRoot,
    destination: InstallDestination,
    target: InstallTarget,
    options: DownloadOptions,
    observation: InstallObservation,
    cx: &mut impl AppContext,
) -> Result<InstallationJob, ReserveError> {
    let key = target.key();
    let is_loader = target.is_loader() && matches!(&destination, InstallDestination::Workspace(_));
    let game_root = destination.tree(&paths).to_path_buf();
    let directory = destination.directory().to_path_buf();
    let request = InstallRequest::for_root(&paths, target, options, &observation.events)?
        .with_retry(observation.retry)
        .with_instance(observation.instance);
    let updates = subscribe_latest::<InstallEvent>(
        &observation.events,
        request.scope(),
        "profile-install-progress",
    );
    let terminal = subscribe_event::<InstallTerminal>(
        &observation.events,
        request.terminal_id(),
        "profile-install-settled",
    );
    let task = cx.background_spawn(async move { destination.run(request) });
    task.detach();
    Ok(InstallationJob {
        key,
        directory,
        is_loader,
        paths,
        game_root,
        updates,
        terminal,
    })
}

pub(crate) struct InstallObservation {
    events: DesktopEvents,
    instance: Option<InstanceId>,
    retry: bool,
}

impl InstallObservation {
    pub(crate) fn new(events: DesktopEvents, instance: Option<InstanceId>, retry: bool) -> Self {
        Self {
            events,
            instance,
            retry,
        }
    }
}

/// A running install: the key its row watches, its progress, and its result.
pub(crate) struct InstallationJob {
    pub(crate) key: String,
    pub(crate) directory: PathBuf,
    pub(crate) is_loader: bool,
    pub(crate) paths: DataRoot,
    pub(crate) game_root: PathBuf,
    pub(crate) updates: LatestSubscription<EventView<InstallEvent>>,
    pub(crate) terminal: (
        ScopedSubscription,
        mpsc::Receiver<EventView<InstallTerminal>>,
    ),
}
