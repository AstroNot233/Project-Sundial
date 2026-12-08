// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use axlauncher_core::desktop::{
    content_catalog::Provider,
    instance_model::{Instance, InstanceId, InstanceRoot},
    modpacks::{CatalogPack, ModpackRequest, ModpackTerminalOutcome},
    settings::{MinecraftRoot, SettingsSnapshot},
};
use axlauncher_ui::{
    App, Context, Entity, NotificationType, WeakEntity, Window, WindowExt, quiet_toast,
    quiet_toast_action,
};

use crate::discover::{Discover, DiscoverEvent, LinkedPack, PackInstall};
use crate::i18n::{interpolate, tr};
use crate::modpacks::attempts::{AttemptEvent, AttemptKey, ModpackAttempts};

use super::RootView;

mod dialogs;

type TakenFolders = Vec<(InstanceRoot, BTreeSet<String>)>;

impl RootView {
    pub(super) fn sync_modpack_context(&self, cx: &mut Context<'_, Self>) {
        let (roots, folders) = self.pack_destinations();
        let linked = self.instances.entries().filter_map(linked_pack).collect();
        self.discover.update(cx, |view, cx| {
            view.set_modpack_context(roots, folders, linked, cx)
        });
    }

    pub(super) fn pack_destinations(&self) -> (Vec<MinecraftRoot>, TakenFolders) {
        let roots = self
            .settings
            .as_ref()
            .map(|settings| settings.minecraft_roots().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        let folders = std::iter::once(InstanceRoot::Workspace)
            .chain(roots.iter().cloned().map(InstanceRoot::Minecraft))
            .map(|root| {
                let folders = self
                    .instances
                    .entries()
                    .filter(|entry| entry.location().belongs_to(&root))
                    .filter_map(folder_name)
                    .collect::<BTreeSet<_>>();
                (root, folders)
            })
            .collect();
        (roots, folders)
    }

    pub(super) fn discover_pack_event(
        &mut self,
        _: &Entity<Discover>,
        event: &DiscoverEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let options = SettingsSnapshot::download_options(self.settings.as_ref());
        let attempts = &self.modpack_attempts;
        match event {
            DiscoverEvent::InstallModpack(request) => {
                self.install_catalog_pack(request, window, cx)
            }
            DiscoverEvent::OpenManualFiles(key) => self.open_pack_files(*key, window, cx),
            DiscoverEvent::ChooseOptions(key) => self.continue_pack_options(*key, cx),
            DiscoverEvent::UpdateOptions(key, choices) => attempts.update(cx, |attempts, cx| {
                attempts.set_options(*key, choices.clone(), cx)
            }),
            DiscoverEvent::ToggleOption(key, id, checked) => attempts.update(cx, |attempts, cx| {
                attempts.toggle_option(*key, id, *checked, cx)
            }),
            DiscoverEvent::CancelAttempt(key) => attempts.read(cx).cancel(*key),
            DiscoverEvent::RetryAttempt(key) => attempts.update(cx, |attempts, cx| {
                attempts.continue_files(*key, options, &self.events, cx)
            }),
            DiscoverEvent::DismissAttempt(key) => {
                attempts.update(cx, |attempts, cx| attempts.dismiss(*key, cx))
            }
        }
    }

    fn install_catalog_pack(
        &self,
        install: &PackInstall,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let pack = &install.pack;
        let request = ModpackRequest::catalog(
            paths,
            CatalogPack {
                provider: pack.provider,
                project_id: pack.project_id.clone(),
                version_id: pack.version_id.clone(),
                preselected: None,
            },
            true,
            install.folder.clone(),
            SettingsSnapshot::download_options(self.settings.as_ref()),
            install.destination.clone(),
        );
        let key = self.modpack_attempts.update(cx, |attempts, cx| {
            attempts.submit_catalog(pack.clone(), request, &self.events, cx)
        });
        self.discover.update(cx, |discover, cx| {
            discover.focus_pack_options(Some(key), cx)
        });
        let message = interpolate(tr(cx, "modpack-toast.started"), &[("name", &pack.name)]);
        window.push_notification(quiet_toast(NotificationType::Info, message, cx), cx);
    }

    pub(super) fn discover_attempt_event(
        &mut self,
        source: &Entity<ModpackAttempts>,
        event: &AttemptEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let AttemptEvent::Finished(key, outcome) = event else {
            return;
        };
        let Some(name) = source.read(cx).get(*key).and_then(|attempt| attempt.name()) else {
            return;
        };
        let Some((tone, message)) = attempt_notice(outcome, name, cx) else {
            return;
        };
        let toast = quiet_toast(tone, message, cx);
        let root = cx.entity().downgrade();
        let key = *key;
        let toast = match *outcome {
            ModpackTerminalOutcome::NeedsOptions { .. } => quiet_toast_action(
                toast,
                "modpack-toast-options",
                tr(cx, "downloads.choose-options"),
                move |window, cx| open_options(&root, key, window, cx),
            ),
            ModpackTerminalOutcome::Installed { instance, .. } => quiet_toast_action(
                toast,
                "modpack-toast-open",
                tr(cx, "modpack-toast.open-instance"),
                move |window, cx| open_instance(&root, instance, window, cx),
            ),
            ModpackTerminalOutcome::NeedsFiles {
                manual_files: 1.., ..
            } => quiet_toast_action(
                toast,
                "modpack-toast-files",
                tr(cx, "modpack-attempt.resolve"),
                move |window, cx| open_files(&root, key, window, cx),
            ),
            _ => toast,
        };
        window.push_notification(toast, cx);
    }
}

fn open_files(root: &WeakEntity<RootView>, key: AttemptKey, window: &mut Window, cx: &mut App) {
    update_root(root, cx, |view, cx| view.open_pack_files(key, window, cx));
}

fn linked_pack(entry: &Instance) -> Option<LinkedPack> {
    let link = entry.pack_link()?;
    Some(LinkedPack {
        provider: Provider::from(link.project.platform()?),
        project_id: link.project.id().to_owned(),
        name: entry.name().to_owned(),
        version_label: link.version_label.clone(),
    })
}

fn open_options(root: &WeakEntity<RootView>, key: AttemptKey, window: &mut Window, cx: &mut App) {
    update_root(root, cx, |view, cx| view.open_pack_options(key, window, cx));
}

fn open_instance(
    root: &WeakEntity<RootView>,
    instance: InstanceId,
    window: &mut Window,
    cx: &mut App,
) {
    update_root(root, cx, |view, cx| {
        view.show_instance_content(instance, window, cx)
    });
}

fn folder_name(entry: &Instance) -> Option<String> {
    entry
        .location()
        .directory()
        .file_name()?
        .to_str()
        .map(str::to_lowercase)
}

fn attempt_notice(
    outcome: &ModpackTerminalOutcome,
    name: &str,
    cx: &App,
) -> Option<(NotificationType, String)> {
    let (tone, key_name, count) = match outcome {
        ModpackTerminalOutcome::NeedsOptions { .. } => (
            NotificationType::Warning,
            "modpack-toast.needs-options",
            None,
        ),
        ModpackTerminalOutcome::NeedsFiles {
            manual_files: 0, ..
        } => return None,
        ModpackTerminalOutcome::NeedsFiles { manual_files, .. } => (
            NotificationType::Warning,
            "modpack-toast.needs-files",
            Some(manual_files.to_string()),
        ),
        ModpackTerminalOutcome::Installed { .. } => {
            (NotificationType::Success, "modpack-toast.installed", None)
        }
        ModpackTerminalOutcome::Failed { .. } => {
            (NotificationType::Error, "modpack-toast.failed", None)
        }
        ModpackTerminalOutcome::Cancelled => return None,
    };
    let reason = match outcome {
        ModpackTerminalOutcome::Failed { reason } => reason,
        _ => "",
    };
    let message = interpolate(
        tr(cx, key_name),
        &[
            ("name", name),
            ("count", count.as_deref().unwrap_or_default()),
            ("reason", reason),
        ],
    );
    Some((tone, message))
}

fn update_root(
    root: &WeakEntity<RootView>,
    cx: &mut App,
    apply: impl FnOnce(&mut RootView, &mut Context<'_, RootView>),
) {
    if let Err(error) = root.update(cx, apply) {
        tracing::debug!(%error, "modpack action arrived after the root view closed");
    }
}
