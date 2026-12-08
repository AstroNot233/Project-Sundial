// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;

use axlauncher_core::desktop::{
    content_catalog::Provider,
    instance_model::{Instance, InstanceId},
    instance_settings::{InstanceTarget, submit_unlink_pack},
    instances::InstanceCommandError,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    Anchor, AnyElement, App, ConfirmationKind, Context, DesignIcon, Div, IconName,
    NotificationType, QuietMenuItem, TagKind, WeakEntity, Window, WindowExt, filled_icon_button,
    h_flex, list_meta, open_quiet_confirmation, quiet_dropdown, quiet_toast, tag,
};

use crate::discover::provider_label;
use crate::i18n::{interpolate, tr};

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
                let view = view.clone();
                menu.item(
                    QuietMenuItem::new(tr(cx, "modpack-link.unlink"))
                        .icon(DesignIcon::Unlink)
                        .danger(true)
                        .on_click(move |window, cx| confirm_unlink(&view, id, window, cx)),
                )
            },
        ))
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
}

const UNLINK_PACK: axlauncher_scheduler::UiKey = "instance-unlink-pack";

fn confirm_unlink(view: &WeakEntity<RootView>, id: InstanceId, window: &mut Window, cx: &mut App) {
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
            if let Err(error) = view.update(cx, |view, cx| view.request_unlink(id, window, cx)) {
                tracing::debug!(%error, "modpack unlink confirmation arrived after the root view closed");
            }
        },
    );
}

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
