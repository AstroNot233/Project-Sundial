// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::{
    installation::{InstallRequest, InstallTarget},
    sources::DownloadOptions,
};
use axlauncher_core::install::prepare::Progress;
use axlauncher_core::state::{MinecraftRoot, SettingsData, profile::Game};
use axlauncher_ui::component::IndexPath;
use axlauncher_ui::{
    AnyElement, App, AppContext, Context, Entity, IntoElement, SearchableVec, Select, SelectState,
    Window, rems,
};
use tokio::sync::watch;

use super::{super::RootView, Choice, Picker, ProfileCreation};
use crate::i18n::tr;

const WORKSPACE: &str = "";

pub(super) struct Destination {
    picker: Entity<Picker>,
    roots: Vec<MinecraftRoot>,
}

impl Destination {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Self {
        let picker =
            cx.new(|cx| SelectState::new(choices(&[], cx), Some(IndexPath::default()), window, cx));
        Self {
            picker,
            roots: Vec::new(),
        }
    }

    pub(super) fn render(&self, disabled: bool, cx: &App) -> AnyElement {
        Select::new(&self.picker)
            .accessibility_label(tr(cx, "instances.create.destination"))
            .menu_width(rems(24.))
            .disabled(disabled)
            .into_any_element()
    }
    pub(super) fn has_minecraft(&self) -> bool {
        !self.roots.is_empty()
    }

    pub(super) fn selected(&self, cx: &App) -> Option<MinecraftRoot> {
        let selected = self.picker.read(cx).selected_value()?;
        self.roots
            .iter()
            .find(|root| selected.as_ref() == root.id().to_string())
            .cloned()
    }

    fn configure(&mut self, roots: Vec<MinecraftRoot>, window: &mut Window, cx: &mut App) {
        let old = self.selected(cx);
        self.picker.update(cx, |picker, cx| {
            picker.set_items(choices(&roots, cx), window, cx);
            let selected = old
                .filter(|root| roots.contains(root))
                .map_or_else(|| WORKSPACE.into(), |root| root.id().to_string().into());
            picker.set_selected_value(&selected, window, cx);
        });
        self.roots = roots;
    }
}

fn choices(roots: &[MinecraftRoot], cx: &App) -> SearchableVec<Choice> {
    let workspace = Choice::new(WORKSPACE, tr(cx, "settings.workspace.label"));
    let registered = roots
        .iter()
        .map(|root| Choice::new(root.id().to_string(), root.path().display().to_string()));
    SearchableVec::new(
        std::iter::once(workspace)
            .chain(registered)
            .collect::<Vec<_>>(),
    )
}

impl ProfileCreation {
    pub(in crate::panel) fn configure_roots(
        &mut self,
        settings: Option<&SettingsData>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let roots = settings
            .into_iter()
            .flat_map(SettingsData::minecraft_roots)
            .cloned()
            .collect();
        self.destination.configure(roots, window, cx);
        cx.notify();
    }

    fn set_progress(&mut self, progress: Option<Progress>, cx: &mut Context<'_, Self>) {
        self.install_progress = progress;
        cx.notify();
    }
}

impl RootView {
    pub(in crate::panel) fn install_new_minecraft(
        &mut self,
        root: MinecraftRoot,
        name: String,
        game: &Game,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((data, target)) = self.paths.as_ref().zip(InstallTarget::for_game(game)) else {
            self.activity
                .error(tr(cx, "instances.create.loader.unsupported"));
            cx.notify();
            return;
        };
        let options = DownloadOptions::from_settings(self.settings.as_ref());
        let request = match InstallRequest::new(data, target, options, &self.events) {
            Ok(request) => request,
            Err(error) => {
                self.activity.error(error.to_string());
                cx.notify();
                return;
            }
        };
        let input = name.clone();
        let (report, mut progress) = watch::channel(Progress::Version);
        self.profile_creation.update(cx, |form, cx| {
            form.set_progress(Some(Progress::Version), cx)
        });
        let mut task = cx.background_spawn(async move {
            request.install_minecraft(&root, &input, |value| {
                if crate::installation_progress::should_report(value) {
                    report.send_replace(value);
                }
            })
        });
        cx.spawn(async move |view, cx| loop {
            tokio::select! {
                result = &mut task => {
                    let _ = view.update(cx, |view, cx| {
                        view.profile_creation.update(cx, |form, cx| form.set_progress(None, cx));
                        view.show_creation(&name, result, cx);
                    });
                    return;
                }
                Ok(()) = progress.changed() => {
                    let value = *progress.borrow_and_update();
                    if view.update(cx, |view, cx| view.profile_creation.update(cx, |form, cx| form.set_progress(Some(value), cx))).is_err() {
                        return;
                    }
                }
            }
        }).detach();
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/frontend/src/panel/profile_creation/destination.rs"]
mod tests;
