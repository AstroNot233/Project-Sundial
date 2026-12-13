// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Values assembled while constructing the root view.

use axlauncher_core::desktop::instance_model::{InstanceDiscovery, InstanceRoot};
use axlauncher_core::desktop::modpacks::ModpackClient;
use axlauncher_core::desktop::settings::{SettingsClient, ThemeChoice};
use axlauncher_core::desktop::{content::ContentClient, events::DesktopEvents};
use axlauncher_scheduler::FrontendScheduler;
use axlauncher_ui::{Entity, InputState};

use crate::Loaded;
use crate::modpacks::attempts::ModpackAttempts;

use super::super::accounts::AccountsPanel;
#[cfg(feature = "dev-tools")]
use super::super::download_debug::DownloadDebug;
use super::super::instances::ContentIndexDebug;
use super::super::java::JavaPanel;
use super::super::profile_creation::ProfileCreation;
use super::super::service_sources::DownloadSources;
use super::GameLanguageField;

pub(in crate::panel) struct RootInit {
    pub(in crate::panel) loaded: Loaded,
    pub(in crate::panel) instances: Vec<(InstanceRoot, InstanceDiscovery)>,
    pub(in crate::panel) events: DesktopEvents,
    pub(in crate::panel) ui: FrontendScheduler,
    pub(in crate::panel) settings_client: Option<SettingsClient>,
    pub(in crate::panel) workspace_input: Entity<InputState>,
    pub(in crate::panel) player_input: Entity<InputState>,
    pub(in crate::panel) profile_creation: Entity<ProfileCreation>,
    pub(in crate::panel) theme: ThemeChoice,
    pub(in crate::panel) game_language: GameLanguageField,
    pub(in crate::panel) modpacks: ModpackClient,
    pub(in crate::panel) modpack_attempts: Entity<ModpackAttempts>,
    pub(in crate::panel) download_sources: DownloadSources,
    pub(in crate::panel) accounts: Entity<AccountsPanel>,
    pub(in crate::panel) java: Entity<JavaPanel>,
    #[cfg(feature = "dev-tools")]
    pub(in crate::panel) download_debug: Entity<DownloadDebug>,
    pub(in crate::panel) content_index: Entity<ContentIndexDebug>,
    pub(in crate::panel) content_client: ContentClient,
}
