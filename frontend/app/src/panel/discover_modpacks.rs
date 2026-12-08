// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use axlauncher_core::desktop::{
    content_catalog::Provider,
    instance_model::{Instance, InstanceId, InstanceRoot},
    modpacks::{ModpackClient, ModpackTerminalOutcome},
    settings::MinecraftRoot,
};
use axlauncher_ui::{
    App, Context, Entity, NotificationType, WeakEntity, Window, WindowExt, quiet_toast,
    quiet_toast_action,
};

use crate::discover::{Discover, DiscoverEvent, LinkedPack};
use crate::i18n::{interpolate, tr};
use crate::modpacks::{
    attempts::{AttemptEvent, AttemptKey, ModpackAttempts},
    install_folder::TakenFolders,
};

use super::RootView;

mod catalog;
mod dialogs;
mod updates;
pub(super) use updates::{CheckedPack, PackCheck};

impl RootView {
    pub(super) fn sync_modpack_context(&mut self, cx: &mut Context<'_, Self>) {
        self.prune_pack_checks();
        let linked = self.instances.entries().filter_map(linked_pack).collect();
        self.discover
            .update(cx, |view, cx| view.set_linked_packs(linked, cx));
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
            DiscoverEvent::OpenModpackInstall(project) => {
                self.open_catalog_pack((**project).clone(), window, cx)
            }
            DiscoverEvent::UpgradeInstance(id) => {
                self.show_instance_content(*id, window, cx);
                self.check_pack_update(*id, window, cx);
            }
        }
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
