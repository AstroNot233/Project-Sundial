// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::rc::Rc;

use axlauncher_core::desktop::{
    instance_model::InstanceId,
    modpacks::{ModpackClient, ModpackInstallError, ModpackRequest, PackUpdate},
    settings::SettingsSnapshot,
};
use axlauncher_ui::{Context, Window};

use crate::modpacks::attempts::{Phase, UpgradeAttempt};
use crate::ui_scheduler::submit_window_reply;

use super::RootView;

pub(in crate::panel) enum PackCheck {
    Checking(Rc<()>),
    UpToDate,
    Available(Box<PackUpdate>),
    Failed(String),
}

impl RootView {
    pub(in crate::panel) fn check_pack_update(
        &mut self,
        id: InstanceId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(self.pack_checks.get(&id), Some(PackCheck::Checking(_)))
            || self.upgrade_pending(id, cx)
        {
            return;
        }
        let Some(entry) = self
            .content_instance_entry(id)
            .filter(|entry| ModpackClient::can_check_update(entry))
        else {
            return;
        };
        let (Some(paths), Some(instance), Some(link)) = (
            self.paths.clone(),
            entry.content_instance(),
            entry.pack_link().cloned(),
        ) else {
            return;
        };
        let marker = Rc::new(());
        self.pack_checks
            .insert(id, PackCheck::Checking(marker.clone()));
        let client = self.modpack_attempts.read(cx).inspector();
        let reply = client.check_update(paths, instance);
        submit_window_reply(
            &self.ui,
            "modpack-check-update",
            reply,
            move |view, result, _, _| {
                let same_link = view
                    .content_instance_entry(id)
                    .and_then(|entry| entry.pack_link())
                    == Some(&link);
                view.finish_pack_check(id, &marker, same_link, result);
            },
            window,
            cx,
        );
        cx.notify();
    }

    fn finish_pack_check(
        &mut self,
        id: InstanceId,
        marker: &Rc<()>,
        same_link: bool,
        result: Result<Option<PackUpdate>, ModpackInstallError>,
    ) {
        if !matches!(self.pack_checks.get(&id), Some(PackCheck::Checking(current)) if Rc::ptr_eq(current, marker))
        {
            return;
        }
        if !same_link {
            self.pack_checks.remove(&id);
            return;
        }
        let status = match result {
            Ok(Some(update)) => PackCheck::Available(Box::new(update)),
            Ok(None) => PackCheck::UpToDate,
            Err(error) => PackCheck::Failed(error.to_string()),
        };
        self.pack_checks.insert(id, status);
    }

    pub(in crate::panel) fn upgrade_pending(
        &self,
        id: InstanceId,
        cx: &axlauncher_ui::App,
    ) -> bool {
        self.modpack_attempts.read(cx).iter().any(|(_, attempt)| {
            attempt
                .upgrade
                .as_ref()
                .is_some_and(|origin| origin.instance == id)
                && !matches!(attempt.phase, Phase::Finished(_))
        })
    }

    pub(in crate::panel) fn request_pack_upgrade(
        &self,
        id: InstanceId,
        cx: &mut Context<'_, Self>,
    ) {
        if self.upgrade_pending(id, cx) {
            return;
        }
        let Some(PackCheck::Available(update)) = self.pack_checks.get(&id) else {
            return;
        };
        let (Some(paths), Some(entry)) = (self.paths.clone(), self.content_instance_entry(id))
        else {
            return;
        };
        let Some(instance) = entry.content_instance() else {
            return;
        };
        let origin = UpgradeAttempt {
            instance: id,
            name: entry.name().to_owned(),
            version: update.version().number.clone(),
        };
        let options = SettingsSnapshot::download_options(self.settings.as_ref());
        let request = ModpackRequest::upgrade(paths, instance, (**update).clone(), options);
        self.modpack_attempts.update(cx, |attempts, cx| {
            attempts.submit_upgrade(origin, request, &self.events, cx)
        });
        cx.notify();
    }
}
