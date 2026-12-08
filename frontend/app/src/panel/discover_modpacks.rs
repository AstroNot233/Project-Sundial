// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use axlauncher_core::desktop::{
    content_catalog::Provider,
    instance_model::{Instance, InstanceId, InstanceRoot},
    instance_settings::validate_folder_name,
    modpacks::{CatalogPack, ModpackClient, ModpackRequest, ModpackTerminalOutcome},
    settings::{MinecraftRoot, SettingsSnapshot},
};
use axlauncher_ui::{
    App, Context, Entity, NotificationType, WeakEntity, Window, WindowExt, quiet_toast,
    quiet_toast_action,
};

use crate::discover::{Discover, DiscoverEvent, LinkedPack, suggest_folder};
use crate::i18n::{interpolate, tr};
use crate::modpacks::attempts::{AttemptEvent, AttemptKey, DiscoverPack, ModpackAttempts};

use super::RootView;

mod dialogs;
mod updates;
pub(super) use updates::PackCheck;

type TakenFolders = Vec<(InstanceRoot, BTreeSet<String>)>;

impl RootView {
    pub(super) fn sync_modpack_context(&self, cx: &mut Context<'_, Self>) {
        let linked = self.instances.entries().filter_map(linked_pack).collect();
        let roots = self.registered_pack_roots();
        self.discover
            .update(cx, |view, cx| view.set_modpack_context(roots, linked, cx));
    }

    fn registered_pack_roots(&self) -> Vec<MinecraftRoot> {
        self.settings
            .as_ref()
            .map(|settings| settings.minecraft_roots().cloned().collect::<Vec<_>>())
            .unwrap_or_default()
    }

    pub(super) fn pack_destinations(&self) -> (Vec<MinecraftRoot>, TakenFolders) {
        let roots = self.registered_pack_roots();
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
        match event {
            DiscoverEvent::InstallModpack(request) => {
                self.install_catalog_pack(request, window, cx)
            }
            DiscoverEvent::UpgradeInstance(id) => {
                self.show_instance_content(*id, window, cx);
                self.check_pack_update(*id, window, cx);
            }
        }
    }

    fn install_catalog_pack(
        &self,
        pack: &DiscoverPack,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        if self.modpack_attempts.read(cx).catalog_pending(pack) {
            return;
        }
        let folder = self.catalog_pack_folder(pack, cx);
        let options = SettingsSnapshot::download_options(self.settings.as_ref());
        let request = match &pack.version_id {
            Some(version) => ModpackRequest::catalog(
                paths,
                CatalogPack {
                    provider: pack.provider,
                    project_id: pack.project_id.clone(),
                    version_id: version.clone(),
                    preselected: None,
                },
                true,
                folder,
                options,
                pack.destination.clone(),
            ),
            None => ModpackRequest::catalog_latest(
                paths,
                pack.provider,
                pack.project_id.clone(),
                folder,
                options,
                pack.destination.clone(),
            ),
        };
        self.modpack_attempts.update(cx, |attempts, cx| {
            attempts.submit_catalog(pack.clone(), request, &self.events, cx)
        });
        let message = interpolate(tr(cx, "modpack-toast.started"), &[("name", &pack.name)]);
        window.push_notification(quiet_toast(NotificationType::Info, message, cx), cx);
    }

    fn catalog_pack_folder(&self, pack: &DiscoverPack, cx: &App) -> String {
        let root = pack
            .destination
            .clone()
            .map_or(InstanceRoot::Workspace, InstanceRoot::Minecraft);
        let folders = self
            .instances
            .entries()
            .filter(|entry| entry.location().belongs_to(&root))
            .filter_map(folder_name)
            .chain(
                self.modpack_attempts
                    .read(cx)
                    .pending_catalog_folders(pack.destination.as_ref())
                    .map(str::to_lowercase),
            )
            .collect();
        suggest_folder(catalog_folder_seed(&pack.name, cx), &folders)
    }

    pub(super) fn discover_attempt_event(
        &mut self,
        source: &Entity<ModpackAttempts>,
        event: &AttemptEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (key, outcome) = match event {
            AttemptEvent::Finished(key, outcome) => (key, outcome),
            AttemptEvent::Changed(key)
                if source
                    .read(cx)
                    .get(*key)
                    .is_some_and(|attempt| attempt.upgrade.is_some()) =>
            {
                return cx.notify();
            }
            AttemptEvent::Changed(_) => return,
        };
        cx.notify();
        let Some(attempt) = source.read(cx).get(*key) else {
            return;
        };
        if let Some(origin) = &attempt.upgrade
            && matches!(
                outcome,
                ModpackTerminalOutcome::UpgradeDrift | ModpackTerminalOutcome::Upgraded { .. }
            )
        {
            self.pack_checks.remove(&origin.instance);
        }
        let Some(name) = attempt.name() else {
            return;
        };
        let version = attempt
            .upgrade
            .as_ref()
            .map_or("", |origin| origin.version.as_str());
        let notice = attempt_notice(outcome, name, version, cx);
        source.update(cx, |attempts, cx| attempts.dismiss(*key, cx));
        let Some(notice) = notice else {
            return;
        };
        show_attempt_toast(outcome, notice, cx.entity().downgrade(), *key, window, cx);
    }
}

fn show_attempt_toast(
    outcome: &ModpackTerminalOutcome,
    (tone, message): (NotificationType, String),
    root: WeakEntity<RootView>,
    key: AttemptKey,
    window: &mut Window,
    cx: &mut App,
) {
    let toast = quiet_toast(tone, message, cx);
    let toast = match *outcome {
        ModpackTerminalOutcome::NeedsOptions { .. } => quiet_toast_action(
            toast,
            "modpack-toast-options",
            tr(cx, "downloads.choose-options"),
            move |window, cx| open_options(&root, key, window, cx),
        ),
        ModpackTerminalOutcome::NeedsReview => quiet_toast_action(
            toast,
            "modpack-toast-review",
            tr(cx, "downloads.review"),
            move |window, cx| {
                update_root(&root, cx, |view, cx| view.open_pack_review(key, window, cx))
            },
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

fn catalog_folder_seed<'a>(title: &'a str, cx: &App) -> &'a str {
    // Leave space for a numeric suffix when several copies of a pack are installed.
    const MAX_SEED_BYTES: usize = 220;
    let seed = title[..title.floor_char_boundary(MAX_SEED_BYTES)]
        .trim()
        .trim_end_matches('.');
    if validate_folder_name(seed).is_ok() {
        seed
    } else {
        tr(cx, "discover.kind.modpack")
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
        upgrade: ModpackClient::can_check_update(entry).then(|| entry.id()),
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
    version: &str,
    cx: &App,
) -> Option<(NotificationType, String)> {
    let (tone, key_name, count) = notice_kind(outcome, version.is_empty())?;
    let reason = match outcome {
        ModpackTerminalOutcome::Failed { reason } => reason,
        ModpackTerminalOutcome::NeedsFiles {
            error: Some(reason),
            ..
        } => reason,
        _ => "",
    };
    let message = interpolate(
        tr(cx, key_name),
        &[
            ("name", name),
            ("version", version),
            ("count", count.as_deref().unwrap_or_default()),
            ("reason", reason),
        ],
    );
    Some((tone, message))
}

fn notice_kind(
    outcome: &ModpackTerminalOutcome,
    installing: bool,
) -> Option<(NotificationType, &'static str, Option<String>)> {
    let (tone, key_name, count) = match outcome {
        ModpackTerminalOutcome::NeedsOptions { .. } => (
            NotificationType::Warning,
            "modpack-toast.needs-options",
            None,
        ),
        ModpackTerminalOutcome::NeedsFiles {
            manual_files: 0,
            error: None,
        } => return None,
        ModpackTerminalOutcome::NeedsFiles {
            manual_files: manual_files @ 1..,
            ..
        } => (
            NotificationType::Warning,
            "modpack-toast.needs-files",
            Some(manual_files.to_string()),
        ),
        ModpackTerminalOutcome::Installed { .. } => {
            (NotificationType::Success, "modpack-toast.installed", None)
        }
        ModpackTerminalOutcome::NeedsReview => {
            (NotificationType::Info, "modpack-toast.needs-review", None)
        }
        ModpackTerminalOutcome::Upgraded {
            backup_cleanup_failed: false,
            ..
        } => (NotificationType::Success, "modpack-toast.upgraded", None),
        ModpackTerminalOutcome::Upgraded {
            backup_cleanup_failed: true,
            ..
        } => (
            NotificationType::Warning,
            "modpack-toast.backup-cleanup-failed",
            None,
        ),
        ModpackTerminalOutcome::UpgradeDrift => {
            (NotificationType::Error, "modpack-toast.upgrade-drift", None)
        }
        ModpackTerminalOutcome::Failed { .. }
        | ModpackTerminalOutcome::NeedsFiles {
            manual_files: 0, ..
        } => (
            NotificationType::Error,
            if installing {
                "modpack-toast.failed"
            } else {
                "modpack-toast.upgrade-failed"
            },
            None,
        ),
        ModpackTerminalOutcome::Cancelled => return None,
    };
    Some((tone, key_name, count))
}

pub(super) fn update_root(
    root: &WeakEntity<RootView>,
    cx: &mut App,
    apply: impl FnOnce(&mut RootView, &mut Context<'_, RootView>),
) {
    if let Err(error) = root.update(cx, apply) {
        tracing::debug!(%error, "modpack action arrived after the root view closed");
    }
}
