// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::rc::Rc;

use axlauncher_core::desktop::{
    bootstrap::DataRoot, content_catalog::VersionSummary, events::DesktopEvents,
    settings::MinecraftRoot,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    App, AppContext, Context, DesignIcon, DialogFooter, Div, Entity, Icon, IconName, InputState,
    NoteTone, QuietTabs, Window, WindowExt, cart_field, cart_note, list_meta, open_quiet_dialog,
    primary_button, secondary_button, text_input, v_flex,
};

use super::{
    attempts::{DiscoverPack, ModpackAttempts},
    catalog_versions::{CatalogProject, CatalogVersions},
    destination::Destination,
    install_folder::{self, TakenFolders},
};
use crate::i18n::{interpolate, tr};
use crate::project_content::provider_label;

pub(crate) struct CatalogInstall {
    pub(crate) pack: DiscoverPack,
    pub(crate) folder: String,
}

pub(crate) struct InstallLocation {
    pub(crate) roots: Vec<MinecraftRoot>,
    pub(crate) folders: TakenFolders,
}

type Submit = Rc<dyn Fn(CatalogInstall, &mut Window, &mut App) -> Result<(), String>>;

pub(crate) fn open_catalog_install(
    project: CatalogProject,
    source: (DataRoot, DesktopEvents),
    location: InstallLocation,
    attempts: Entity<ModpackAttempts>,
    submit: Submit,
    window: &mut Window,
    cx: &mut App,
) {
    let form = cx.new(|cx| CatalogForm::new(project, source, location, attempts, window, cx));
    form.read(cx)
        .versions
        .clone()
        .update(cx, CatalogVersions::load);
    show_form(form, submit, window, cx);
}

fn show_form(form: Entity<CatalogForm>, submit: Submit, window: &mut Window, cx: &mut App) {
    open_quiet_dialog(window, cx, move |dialog, _, cx| {
        let (body, footer) = form.update(cx, |form, cx| {
            (form.body(cx), form.footer(submit.clone(), cx))
        });
        dialog
            .title(tr(cx, "modpack-install.title"))
            .child(body)
            .footer(footer)
    });
}

struct CatalogForm {
    project: CatalogProject,
    name: Entity<InputState>,
    destination: Destination,
    folders: TakenFolders,
    versions: Entity<CatalogVersions>,
    alternative_versions: Option<Entity<CatalogVersions>>,
    attempts: Entity<ModpackAttempts>,
    submission_error: Option<String>,
    submitted: bool,
}

impl CatalogForm {
    fn new(
        project: CatalogProject,
        (paths, events): (DataRoot, DesktopEvents),
        location: InstallLocation,
        attempts: Entity<ModpackAttempts>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let seed = install_folder::suggested(&project.name, &location.folders, None, cx);
        let name = cx.new(|cx| InputState::new(window, cx).default_value(seed));
        cx.observe(&name, |_, _, cx| cx.refresh_windows()).detach();
        let mut destination = Destination::new(window, cx);
        destination.configure_choices(location.roots, window, cx);
        destination.observe(cx);
        cx.observe(&attempts, |_, _, cx| cx.refresh_windows())
            .detach();
        let versions = cx.new(|_| CatalogVersions::new(&project, Some(paths), events));
        Self {
            project,
            name,
            destination,
            folders: location.folders,
            versions,
            alternative_versions: None,
            attempts,
            submission_error: None,
            submitted: false,
        }
    }

    fn body(&self, cx: &Context<'_, Self>) -> Div {
        let version = self.versions.read(cx).selected();
        let pack = version.map(|version| self.pack(version, cx));
        let busy = pack
            .as_ref()
            .is_some_and(|pack| self.attempts.read(cx).catalog_pending(pack));
        let folder = self.folder(cx);
        v_flex()
            .gap_3()
            .child(list_meta(
                Some(DesignIcon::Package.into()),
                self.project.name.clone(),
                cx,
            ))
            .children(self.sources(cx))
            .child(self.versions.clone())
            .child(cart_field(
                tr(cx, "instances.create.destination"),
                self.destination
                    .render_catalog("modpack-install-destination", cx),
                cx,
            ))
            .child(cart_field(
                tr(cx, "modpacks.folder-name"),
                text_input(&self.name, false, cx)
                    .id("modpack-install-folder")
                    .aria_label(tr(cx, "modpacks.folder-name")),
                cx,
            ))
            .child(folder_note(folder, cx))
            .when(busy, |form| {
                form.child(cart_note(
                    tr(cx, "discover.modpack.in-downloads"),
                    NoteTone::Muted,
                    None,
                    cx,
                ))
            })
            .children(
                self.submission_error
                    .as_ref()
                    .map(|error| error_note(error.clone(), cx)),
            )
    }

    fn sources(&self, cx: &Context<'_, Self>) -> Option<Div> {
        let current = self.project.provider;
        let (other, _) = self.project.alternatives.as_ref()?;
        let mut providers = [current, *other];
        providers.sort();
        let selected = usize::from(current > *other);
        let tabs = providers
            .into_iter()
            .fold(
                QuietTabs::segmented("modpack-install-source"),
                |tabs, provider| tabs.tab(None, provider_label(provider)),
            )
            .selected_index(selected)
            .on_change(cx.listener(Self::select_source));
        Some(cart_field(tr(cx, "discover.source"), tabs, cx))
    }

    fn select_source(&mut self, index: &usize, _: &mut Window, cx: &mut Context<'_, Self>) {
        if self
            .project
            .alternatives
            .as_ref()
            .is_some_and(|(source, _)| *index == usize::from(self.project.provider > *source))
        {
            return;
        }
        let Some((provider, id)) = self.project.alternatives.take() else {
            return;
        };
        let previous = (
            std::mem::replace(&mut self.project.provider, provider),
            std::mem::replace(&mut self.project.project_id, id),
        );
        self.project.alternatives = Some(previous);
        self.project.preferred = None;
        self.submission_error = None;
        let versions = self.alternative_versions.take().unwrap_or_else(|| {
            let versions = self.versions.read(cx).for_project(&self.project);
            let versions = cx.new(|_| versions);
            versions.update(cx, CatalogVersions::load);
            versions
        });
        self.alternative_versions = Some(std::mem::replace(&mut self.versions, versions));
        cx.refresh_windows();
    }

    fn folder(&self, cx: &App) -> Result<String, String> {
        install_folder::validate(
            &self.name.read(cx).value(),
            &self.folders,
            self.destination.selected(cx).as_ref(),
            cx,
        )
    }

    fn pack(&self, version: &VersionSummary, cx: &App) -> DiscoverPack {
        DiscoverPack {
            provider: self.project.provider,
            project_id: self.project.project_id.clone(),
            version_id: version.id.clone(),
            name: self.project.name.clone(),
            destination: self.destination.selected(cx),
        }
    }

    fn request(&self, cx: &App) -> Option<CatalogInstall> {
        if self.submitted {
            return None;
        }
        let pack = self.pack(self.versions.read(cx).selected()?, cx);
        (!self.attempts.read(cx).catalog_pending(&pack)).then_some(())?;
        Some(CatalogInstall {
            pack,
            folder: self.folder(cx).ok()?,
        })
    }

    fn footer(&self, submit: Submit, cx: &Context<'_, Self>) -> DialogFooter {
        let cancel = secondary_button("modpack-install-cancel", false, cx)
            .label(tr(cx, "modpacks.cancel"))
            .on_click(|_, window, cx| window.close_dialog(cx));
        let confirm = primary_button("modpack-install-confirm", self.request(cx).is_none(), cx)
            .label(tr(cx, "modpacks.install"))
            .on_click(cx.listener(move |form, _, window, cx| form.submit(&submit, window, cx)));
        DialogFooter::new().child(cancel).child(confirm)
    }

    fn submit(&mut self, submit: &Submit, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(request) = self.request(cx) else {
            return;
        };
        match submit(request, window, cx) {
            Ok(()) => {
                self.submitted = true;
                window.close_dialog(cx);
            }
            Err(error) => {
                self.submission_error = Some(error);
                cx.refresh_windows();
            }
        }
    }
}

fn folder_note(folder: Result<String, String>, cx: &App) -> Div {
    match folder {
        Ok(folder) => cart_note(
            interpolate(
                tr(cx, "modpack-panel.folder-preview"),
                &[("folder", &folder)],
            ),
            NoteTone::Muted,
            None,
            cx,
        ),
        Err(error) => error_note(error, cx),
    }
}

fn error_note(error: String, cx: &App) -> Div {
    cart_note(
        error,
        NoteTone::Danger,
        Some(Icon::new(IconName::TriangleAlert)),
        cx,
    )
}

#[cfg(test)]
#[path = "../../../../tests/frontend/app/src/modpacks/catalog_install.rs"]
mod tests;
