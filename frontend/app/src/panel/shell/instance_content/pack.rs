// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;

use axlauncher_core::desktop::{
    content_catalog::Provider,
    instance_model::{Instance, InstanceId},
    instance_settings::{InstanceTarget, submit_unlink_pack},
    instances::InstanceCommandError,
    modpacks::ModpackClient,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    Anchor, AnyElement, App, Button, ConfirmationKind, Context, DesignIcon, Div, Icon, IconName,
    NoteTone, NotificationType, QuietMenuItem, TagKind, WeakEntity, Window, WindowExt, cart_note,
    compact_secondary_button, filled_icon_button, h_flex, list_meta, open_quiet_confirmation,
    quiet_dropdown, quiet_toast, tag, tonal_button,
};

use crate::i18n::{interpolate, tr};
use crate::panel::discover_modpacks::PackCheck;
use crate::project_content::provider_label;

use super::RootView;

pub(super) fn pack_meta(entry: &Instance, cx: &App) -> Option<Div> {
    let link = entry.pack_link()?;
    let provider = Provider::from(link.project.platform()?);
    let label = interpolate(
        tr(cx, "modpack-link.meta"),
        &[("version", &link.version_label)],
    );
    Some(
        h_flex()
            .gap_1p5()
            .child(tag(
                "instance-pack-source",
                TagKind::Source,
                provider_label(provider),
                cx,
            ))
            .child(list_meta(Some(DesignIcon::Package.into()), label, cx)),
    )
}

impl RootView {
    pub(super) fn pack_actions(
        &self,
        entry: &Instance,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        entry.pack_link()?;
        let id = entry.id();
        let can_check = ModpackClient::can_check_update(entry);
        let checking = matches!(self.pack_check(entry), Some(PackCheck::Checking(_)))
            || self.upgrade_pending(id, cx);
        let view = cx.entity().downgrade();
        let trigger = filled_icon_button(
            "instance-more",
            IconName::EllipsisVertical,
            tr(cx, "instances.more"),
            false,
            cx,
        );
        Some(quiet_dropdown(
            trigger,
            Anchor::TopRight,
            false,
            move |menu, _, cx| {
                let menu = match can_check {
                    true => menu.item(Self::check_item(view.clone(), id, checking, cx)),
                    false => menu,
                };
                let view = view.clone();
                menu.item(
                    QuietMenuItem::new(tr(cx, "modpack-link.unlink"))
                        .icon(DesignIcon::Unlink)
                        .danger(true)
                        .on_click(move |window, cx| Self::confirm_unlink(&view, id, window, cx)),
                )
            },
        ))
    }

    pub(super) fn pack_update_strip(
        &self,
        entry: &Instance,
        cx: &Context<'_, Self>,
    ) -> Option<Div> {
        let link = entry.pack_link()?;
        let id = entry.id();
        let (label, tone, icon, action) = match self.pack_check(entry)? {
            PackCheck::Checking(_) => (
                tr(cx, "modpack-link.checking").to_owned(),
                NoteTone::Muted,
                IconName::RefreshCw,
                None,
            ),
            PackCheck::UpToDate => (
                tr(cx, "modpack-link.up-to-date").to_owned(),
                NoteTone::Success,
                IconName::CircleCheck,
                None,
            ),
            PackCheck::Available(update) => {
                let button = Self::update_button(id, self.upgrade_pending(id, cx), cx);
                let label = interpolate(
                    tr(cx, "modpack-link.available"),
                    &[
                        ("new", &update.version().number),
                        ("current", &link.version_label),
                    ],
                );
                (label, NoteTone::Accent, IconName::Info, Some(button))
            }
            PackCheck::Failed(error) => {
                let button = Self::recheck_button(id, cx);
                (
                    interpolate(tr(cx, "modpack-link.check-failed"), &[("error", error)]),
                    NoteTone::Danger,
                    IconName::TriangleAlert,
                    Some(button),
                )
            }
        };
        Some(
            h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .py_1p5()
                .child(cart_note(label, tone, Some(Icon::new(icon)), cx))
                .children(action),
        )
    }

    fn request_unlink(&self, id: InstanceId, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(entry) = self
            .content_instance_entry(id)
            .filter(|entry| entry.pack_link().is_some())
        else {
            return;
        };
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let Some(target) = InstanceTarget::for_root(entry, &paths) else {
            return;
        };
        let name = entry.name().to_owned();
        let reply = submit_unlink_pack(Arc::new(target), paths, self.events.clone());
        crate::ui_scheduler::submit_window_reply(
            &self.ui,
            UNLINK_PACK,
            reply,
            move |_, outcome, window, cx| report_unlink(&name, outcome, window, cx),
            window,
            cx,
        );
    }

    fn check_item(
        view: WeakEntity<Self>,
        id: InstanceId,
        checking: bool,
        cx: &App,
    ) -> QuietMenuItem {
        QuietMenuItem::new(tr(cx, "modpack-link.check"))
            .icon(IconName::RefreshCw)
            .disabled(checking)
            .on_click(move |window, cx| {
                Self::update_root(&view, cx, |view, cx| view.check_pack_update(id, window, cx))
            })
    }

    fn update_button(id: InstanceId, pending: bool, cx: &Context<'_, Self>) -> Button {
        let label = if pending {
            "modpack-link.updating"
        } else {
            "modpack-link.update"
        };
        tonal_button("instance-pack-update", pending, cx)
            .label(tr(cx, label))
            .on_click(cx.listener(move |view, _, _, cx| view.request_pack_upgrade(id, cx)))
    }

    fn recheck_button(id: InstanceId, cx: &Context<'_, Self>) -> Button {
        compact_secondary_button("instance-pack-recheck", false, cx)
            .label(tr(cx, "modpack-panel.retry"))
            .on_click(
                cx.listener(move |view, _, window, cx| view.check_pack_update(id, window, cx)),
            )
    }

    fn confirm_unlink(view: &WeakEntity<Self>, id: InstanceId, window: &mut Window, cx: &mut App) {
        let Some(root) = view.upgrade() else {
            return;
        };
        let Some(entry) = root.read(cx).content_instance_entry(id) else {
            return;
        };
        let title = interpolate(
            tr(cx, "modpack-link.unlink-title"),
            &[("name", entry.name())],
        );
        let view = view.clone();
        open_quiet_confirmation(
            window,
            cx,
            ConfirmationKind::Destructive,
            title,
            tr(cx, "modpack-link.unlink-description"),
            (
                tr(cx, "modpacks.cancel"),
                tr(cx, "modpack-link.unlink-confirm"),
            ),
            move |window, cx| {
                Self::update_root(&view, cx, |view, cx| view.request_unlink(id, window, cx));
            },
        );
    }
}

const UNLINK_PACK: axlauncher_scheduler::UiKey = "instance-unlink-pack";

fn report_unlink(
    name: &str,
    outcome: Result<(), InstanceCommandError>,
    window: &mut Window,
    cx: &mut App,
) {
    let (tone, message) = match outcome {
        Ok(()) => (
            NotificationType::Success,
            interpolate(tr(cx, "modpack-toast.unlinked"), &[("name", name)]),
        ),
        Err(error) => (
            NotificationType::Error,
            interpolate(
                tr(cx, "modpack-toast.unlink-failed"),
                &[("reason", &error.to_string())],
            ),
        ),
    };
    window.push_notification(quiet_toast(tone, message, cx), cx);
}
