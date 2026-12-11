// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The project type filter and its localized choices.

use axlauncher_core::desktop::content_catalog::{ProjectKind, SearchScope};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    App, Context, Entity, IndexPath, SelectEvent, SelectItem, SelectState, SharedString, Window,
};

use super::{Discover, Mode, tr};

pub(super) type KindPicker = Entity<SelectState<Vec<KindOption>>>;

#[derive(Clone)]
pub(super) struct KindOption(ProjectKind, &'static str);

impl SelectItem for KindOption {
    type Value = ProjectKind;

    fn title(&self) -> SharedString {
        self.1.into()
    }

    fn value(&self) -> &Self::Value {
        &self.0
    }
}

impl Discover {
    pub(super) fn new_kind_picker(
        scope: SearchScope,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> KindPicker {
        let options = kind_options(scope, cx);
        let default = options
            .iter()
            .position(|option| option.0 == ProjectKind::Modpack)
            .map(IndexPath::new);
        let picker = cx.new(|cx| SelectState::new(options, default, window, cx));
        cx.subscribe_in(&picker, window, Self::kind_confirmed)
            .detach();
        picker
    }

    pub(crate) fn refresh_kind_picker(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let options = kind_options(self.lookup_scope(), cx);
        let selected = self.kind(cx);
        let selected = options
            .iter()
            .find(|option| option.0 == selected)
            .map_or(ProjectKind::Modpack, |option| option.0);
        self.kind_picker.update(cx, |picker, cx| {
            picker.set_items(options, window, cx);
            picker.set_selected_value(&selected, window, cx);
        });
    }

    pub(super) fn kind(&self, cx: &App) -> ProjectKind {
        self.kind_picker
            .read(cx)
            .selected_value()
            .copied()
            .unwrap_or(ProjectKind::Modpack)
    }

    fn kind_confirmed(
        &mut self,
        _: &KindPicker,
        event: &SelectEvent<Vec<KindOption>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let SelectEvent::Confirm(Some(_)) = event else {
            return;
        };
        self.clear_results(cx);
        if self.mode == Mode::Search {
            self.submit(window, cx);
        }
    }
}

fn kind_options(scope: SearchScope, cx: &App) -> Vec<KindOption> {
    ProjectKind::for_scope(scope)
        .map(|kind| KindOption(kind, kind_label(kind, cx)))
        .collect()
}

pub(super) fn kind_label(kind: ProjectKind, cx: &App) -> &'static str {
    let key = match kind {
        ProjectKind::Mod => "discover.kind.mod",
        ProjectKind::Modpack => "discover.kind.modpack",
        ProjectKind::ResourcePack => "discover.kind.resource-pack",
        ProjectKind::Shader => "discover.kind.shader",
        ProjectKind::DataPack => "discover.kind.data-pack",
        ProjectKind::Plugin => "discover.kind.plugin",
        ProjectKind::World => "discover.kind.world",
        ProjectKind::Customization => "discover.kind.customization",
        ProjectKind::AddOn => "discover.kind.add-on",
    };
    tr(cx, key)
}
