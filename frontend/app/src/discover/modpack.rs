// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use axlauncher_core::desktop::{
    instance_model::InstanceRoot, instance_settings::validate_folder_name, settings::MinecraftRoot,
};
use axlauncher_ui::{
    App, AppContext, Context, Entity, EventEmitter, InputEvent, InputState, ScrollHandle, Window,
    point, px,
};

use super::{
    Discover, FrontendScheduler, Page, ProjectKind, ProjectSummary, Provider, VersionSummary,
    ui_scheduler,
};
use crate::modpacks::attempts::{AttemptEvent, AttemptKey, DiscoverPack, ModpackAttempts, Phase};

mod versions;

/// The scroll origin when a paused attempt opens its inline choices.
const LIST_TOP: axlauncher_ui::Pixels = px(0.);

pub(crate) enum DiscoverEvent {
    InstallModpack(PackInstall),
    UpdateOptions(AttemptKey, BTreeSet<String>),
    ToggleOption(AttemptKey, String, bool),
    ChooseOptions(AttemptKey),
    CancelAttempt(AttemptKey),
    RetryAttempt(AttemptKey),
    DismissAttempt(AttemptKey),
    OpenManualFiles(AttemptKey),
}

impl EventEmitter<DiscoverEvent> for Discover {}

pub(crate) struct PackInstall {
    pub(crate) pack: DiscoverPack,
    pub(crate) folder: String,
    pub(crate) destination: Option<MinecraftRoot>,
}

pub(crate) struct LinkedPack {
    pub(crate) provider: Provider,
    pub(crate) project_id: String,
    pub(crate) name: String,
    pub(crate) version_label: String,
}

pub(super) struct ModpackForm {
    pub(super) chosen: Option<ChosenPack>,
    pub(super) versions: VersionList,
    version: Option<String>,
    pinned: Option<VersionSummary>,
    show_prerelease: bool,
    pub(super) name: Entity<InputState>,
    name_edited: bool,
    suggested: String,
    pub(super) destination: Option<MinecraftRoot>,
    pub(super) roots: Vec<MinecraftRoot>,
    folders: Vec<(InstanceRoot, BTreeSet<String>)>,
    pub(super) linked: Vec<LinkedPack>,
    pub(super) focused: Option<AttemptKey>,
    pub(super) scroll: ScrollHandle,
    pub(super) attempts: Entity<ModpackAttempts>,
    request: Option<futures::channel::oneshot::Sender<()>>,
    scheduler: FrontendScheduler,
}

#[derive(Clone)]
pub(super) struct ChosenPack {
    pub(super) provider: Provider,
    pub(super) project_id: String,
    pub(super) name: String,
    pub(super) icon_url: Option<String>,
}

pub(super) enum VersionList {
    Idle,
    Loading,
    Ready(Page<VersionSummary>),
    Failed(String),
}

impl ModpackForm {
    pub(super) fn new(
        attempts: Entity<ModpackAttempts>,
        window: &mut Window,
        cx: &mut Context<'_, Discover>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&name, window, Discover::modpack_name_event)
            .detach();
        cx.subscribe(&attempts, Discover::pack_attempt_changed)
            .detach();
        Self {
            chosen: None,
            versions: VersionList::Idle,
            version: None,
            pinned: None,
            show_prerelease: false,
            name,
            name_edited: false,
            suggested: String::new(),
            destination: None,
            roots: Vec::new(),
            folders: Vec::new(),
            linked: Vec::new(),
            focused: None,
            scroll: ScrollHandle::new(),
            attempts,
            request: None,
            scheduler: ui_scheduler(cx),
        }
    }

    pub(super) fn clear(&mut self) {
        self.request = None;
        self.scheduler.cancel_pending();
        self.chosen = None;
        self.versions = VersionList::Idle;
        self.version = None;
        self.pinned = None;
        self.focused = None;
    }

    pub(super) fn selected(&self) -> Option<&VersionSummary> {
        self.versions()
            .iter()
            .find(|item| self.version.as_deref() == Some(item.id.as_str()))
    }

    pub(super) fn versions(&self) -> &[VersionSummary] {
        match &self.versions {
            VersionList::Ready(page) => &page.items,
            _ => &[],
        }
    }

    pub(super) fn has_release(&self) -> bool {
        self.versions().iter().any(is_release)
    }

    pub(super) fn shows_prerelease(&self) -> bool {
        self.show_prerelease || !self.has_release() && !self.versions().is_empty()
    }

    pub(super) fn visible(&self) -> impl Iterator<Item = &VersionSummary> {
        let show_prerelease = self.shows_prerelease();
        self.versions()
            .iter()
            .filter(move |item| show_prerelease || is_release(item))
    }

    fn select_default(&mut self) {
        if self
            .selected()
            .is_some_and(|version| self.shows_prerelease() || is_release(version))
        {
            return;
        }
        let first = self.visible().next().map(|item| item.id.clone());
        self.version = first;
    }

    pub(super) fn destination_root(&self) -> InstanceRoot {
        self.destination
            .clone()
            .map_or(InstanceRoot::Workspace, InstanceRoot::Minecraft)
    }

    fn taken_folders(&self) -> Option<&BTreeSet<String>> {
        let destination = self.destination_root();
        self.folders
            .iter()
            .find_map(|(root, folders)| (*root == destination).then_some(folders))
    }

    pub(super) fn suggested_folder(&self, name: &str) -> String {
        self.taken_folders()
            .map_or_else(|| name.to_owned(), |folders| suggest_folder(name, folders))
    }

    pub(super) fn duplicate(&self, cx: &App) -> bool {
        let Some(pack) = &self.chosen else {
            return false;
        };
        let Some(version) = &self.version else {
            return false;
        };
        let matches_pack = |origin: &DiscoverPack| {
            origin.provider == pack.provider
                && origin.project_id == pack.project_id
                && origin.version_id == *version
        };
        self.attempts
            .read(cx)
            .iter()
            .filter(|(_, attempt)| !matches!(attempt.phase, Phase::Finished(_)))
            .filter_map(|(_, attempt)| attempt.discover.as_ref())
            .any(matches_pack)
    }

    pub(super) fn folder(&self, cx: &App) -> Result<String, String> {
        let name = self.name.read(cx).value();
        let folder = name.trim();
        if folder.is_empty() {
            return Err(super::tr(cx, "modpack-panel.folder-empty").into());
        }
        validate_folder_name(folder).map_err(|error| error.to_string())?;
        let suggestion = self.suggested_folder(folder);
        if suggestion != folder {
            return Err(crate::i18n::interpolate(
                super::tr(cx, "modpack-panel.folder-taken"),
                &[("suggestion", &suggestion)],
            ));
        }
        Ok(folder.to_owned())
    }
}

impl Discover {
    fn pack_attempt_changed(
        &mut self,
        attempts: Entity<ModpackAttempts>,
        event: &AttemptEvent,
        cx: &mut Context<'_, Self>,
    ) {
        let key = match event {
            AttemptEvent::Changed(key) | AttemptEvent::Finished(key, _) => *key,
        };
        if self.modpack.focused == Some(key) && attempts.read(cx).get(key).is_none() {
            self.modpack.focused = None;
        }
        cx.notify();
    }
    pub(crate) fn set_modpack_context(
        &mut self,
        roots: Vec<MinecraftRoot>,
        folders: Vec<(InstanceRoot, BTreeSet<String>)>,
        linked: Vec<LinkedPack>,
        cx: &mut Context<'_, Self>,
    ) {
        if self
            .modpack
            .destination
            .as_ref()
            .is_some_and(|root| !roots.contains(root))
        {
            self.modpack.destination = None;
        }
        self.modpack.roots = roots;
        self.modpack.folders = folders;
        self.modpack.linked = linked;
        cx.notify();
    }

    pub(super) fn modpack_panel_open(&self, cx: &App) -> bool {
        self.kind(cx) == Some(ProjectKind::Modpack) && self.instance_search().is_none()
    }

    pub(super) fn choose_modpack(
        &mut self,
        project: &ProjectSummary,
        preselect: Option<VersionSummary>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.modpack.clear();
        let name = super::view::primary_name(project, cx).to_owned();
        if !self.modpack.name_edited {
            self.modpack.suggested = self.modpack.suggested_folder(&name);
            let suggestion = self.modpack.suggested.clone();
            self.modpack
                .name
                .update(cx, |input, cx| input.set_value(suggestion, window, cx));
        }
        self.modpack.chosen = Some(ChosenPack {
            provider: self.provider,
            project_id: project.id.clone(),
            name,
            icon_url: project.icon_url.clone(),
        });
        self.modpack.version = preselect.as_ref().map(|version| version.id.clone());
        self.modpack.show_prerelease = preselect
            .as_ref()
            .is_some_and(|version| !is_release(version));
        self.modpack.pinned = preselect;
        self.kind_picker.update(cx, |picker, cx| {
            picker.set_selected_value(&Some(ProjectKind::Modpack), window, cx)
        });
        self.load_pack_versions(None, window, cx);
    }

    pub(super) fn is_pack_version_selected(&self, id: &str) -> bool {
        self.modpack.version.as_deref() == Some(id)
    }

    pub(super) fn select_pack_version(&mut self, version: String, cx: &mut Context<'_, Self>) {
        self.modpack.version = Some(version);
        cx.notify();
    }

    pub(super) fn select_pack_destination(
        &mut self,
        destination: Option<MinecraftRoot>,
        cx: &mut Context<'_, Self>,
    ) {
        self.modpack.destination = destination.filter(|root| self.modpack.roots.contains(root));
        cx.notify();
    }

    pub(super) fn show_prerelease(&mut self, checked: bool, cx: &mut Context<'_, Self>) {
        self.modpack.show_prerelease = checked;
        self.modpack.select_default();
        cx.notify();
    }

    pub(crate) fn focus_pack_options(
        &mut self,
        key: Option<AttemptKey>,
        cx: &mut Context<'_, Self>,
    ) {
        self.modpack.focused = key;
        if key.is_some() {
            self.modpack.scroll.set_offset(point(LIST_TOP, LIST_TOP));
        }
        cx.notify();
    }

    fn modpack_name_event(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.modpack.name_edited |=
                    input.read(cx).value().as_ref() != self.modpack.suggested
            }
            InputEvent::PressEnter {
                secondary: false,
                shift: false,
            } if self.modpack_panel_open(cx) => self.request_pack_install(cx),
            _ => return,
        }
        cx.notify();
    }

    pub(super) fn request_pack_install(&mut self, cx: &mut Context<'_, Self>) {
        if self.paths.is_none() || self.modpack.duplicate(cx) {
            return;
        }
        let Some(chosen) = &self.modpack.chosen else {
            return;
        };
        let Some(version) = self.modpack.selected() else {
            return;
        };
        let Ok(folder) = self.modpack.folder(cx) else {
            return;
        };
        cx.emit(DiscoverEvent::InstallModpack(PackInstall {
            pack: DiscoverPack {
                provider: chosen.provider,
                project_id: chosen.project_id.clone(),
                version_id: version.id.clone(),
                name: chosen.name.clone(),
                version_label: version.number.clone(),
                icon_url: chosen.icon_url.clone(),
            },
            folder,
            destination: self.modpack.destination.clone(),
        }));
    }
}

fn is_release(item: &VersionSummary) -> bool {
    item.channel == Some(axlauncher_core::desktop::content_catalog::ReleaseChannel::Release)
}

pub(crate) fn suggest_folder(name: &str, folders: &BTreeSet<String>) -> String {
    if !folders.contains(&name.to_lowercase()) {
        return name.to_owned();
    }
    (2..)
        .map(|number| format!("{name} ({number})"))
        .find(|suggestion| !folders.contains(&suggestion.to_lowercase()))
        .unwrap_or_else(|| name.to_owned())
}

#[cfg(test)]
#[path = "../../../../tests/frontend/app/src/discover/modpack.rs"]
mod tests;
