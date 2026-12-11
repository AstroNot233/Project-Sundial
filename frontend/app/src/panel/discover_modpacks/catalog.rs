// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::rc::Rc;

use axlauncher_core::desktop::{
    bootstrap::DataRoot,
    instance_model::InstanceRoot,
    modpacks::{CatalogPack, ModpackRequest},
    settings::{MinecraftRoot, SettingsSnapshot},
};
use axlauncher_ui::{App, Context, NotificationType, WeakEntity, Window, WindowExt, quiet_toast};

use super::RootView;
use crate::i18n::{interpolate, tr};
use crate::modpacks::attempts::AttemptOrigin;
use crate::modpacks::{
    catalog_install::{CatalogInstall, InstallLocation, open_catalog_install},
    catalog_versions::CatalogProject,
    install_folder::{self, TakenFolders},
};

impl RootView {
    pub(super) fn open_catalog_pack(
        &self,
        project: CatalogProject,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let (roots, folders) = self.catalog_destinations(cx);
        let root = cx.entity().downgrade();
        let captured = paths.clone();
        let submit = Rc::new(move |request, window: &mut Window, cx: &mut App| {
            Self::submit_catalog_dialog(&root, &captured, request, window, cx)
        });
        open_catalog_install(
            project,
            (paths, self.events.clone()),
            InstallLocation { roots, folders },
            self.modpack_attempts.clone(),
            submit,
            window,
            cx,
        );
    }

    fn catalog_destinations(&self, cx: &App) -> (Vec<MinecraftRoot>, TakenFolders) {
        let (roots, mut folders) = self.pack_destinations();
        let attempts = self.modpack_attempts.read(cx);
        for (root, names) in &mut folders {
            let destination = match root {
                InstanceRoot::Workspace => None,
                InstanceRoot::Minecraft(root) => Some(&*root),
            };
            names.extend(
                attempts
                    .pending_catalog_folders(destination)
                    .map(str::to_lowercase),
            );
        }
        (roots, folders)
    }

    fn install_catalog_pack(
        &self,
        paths: &DataRoot,
        install: CatalogInstall,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), String> {
        if self
            .paths
            .as_ref()
            .is_none_or(|current| !current.same_content_scope(paths))
        {
            return Err(tr(cx, "modpack-install.destination-changed").into());
        }
        let pack = install.pack;
        if self.modpack_attempts.read(cx).catalog_pending(&pack) {
            return Err(tr(cx, "discover.modpack.in-downloads").into());
        }
        let (roots, folders) = self.catalog_destinations(cx);
        if pack
            .destination
            .as_ref()
            .is_some_and(|root| !roots.contains(root))
        {
            return Err(tr(cx, "modpack-install.destination-changed").into());
        }
        let folder =
            install_folder::validate(&install.folder, &folders, pack.destination.as_ref(), cx)?;
        let request = ModpackRequest::catalog(
            paths.clone(),
            CatalogPack {
                provider: pack.provider,
                project_id: pack.project_id.clone(),
                version_id: pack.version_id.clone(),
                preselected: None,
            },
            true,
            folder,
            SettingsSnapshot::download_options(self.settings.as_ref()),
            pack.destination.clone(),
        );
        let message = interpolate(tr(cx, "modpack-toast.started"), &[("name", &pack.name)]);
        self.modpack_attempts.update(cx, |attempts, cx| {
            attempts.submit(
                Some(AttemptOrigin::Catalog(pack)),
                request,
                &self.events,
                cx,
            )
        });
        window.push_notification(quiet_toast(NotificationType::Info, message, cx), cx);
        Ok(())
    }

    fn submit_catalog_dialog(
        root: &WeakEntity<Self>,
        paths: &DataRoot,
        request: CatalogInstall,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<(), String> {
        root.update(cx, |view, cx| {
            view.install_catalog_pack(paths, request, window, cx)
        })
        .map_err(|error| error.to_string())?
    }
}
