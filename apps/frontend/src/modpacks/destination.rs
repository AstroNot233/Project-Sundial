// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::settings::{MinecraftRoot, SettingsSnapshot};
use axlauncher_ui::component::IndexPath;
use axlauncher_ui::{
    AnyElement, App, AppContext, Entity, IntoElement, SearchableVec, Select, SelectItem,
    SelectState, SharedString, Window, rems,
};

use crate::i18n::tr;

type Picker = SelectState<SearchableVec<Choice>>;

#[derive(Clone)]
struct Choice {
    id: SharedString,
    label: SharedString,
}

impl Choice {
    fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}

impl SelectItem for Choice {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.id
    }
}

const WORKSPACE: &str = "";

pub(crate) struct Destination {
    picker: Entity<Picker>,
    roots: Vec<MinecraftRoot>,
}

impl Destination {
    pub(crate) fn new(window: &mut Window, cx: &mut App) -> Self {
        let picker =
            cx.new(|cx| SelectState::new(choices(&[], cx), Some(IndexPath::default()), window, cx));
        Self {
            picker,
            roots: Vec::new(),
        }
    }

    pub(crate) fn render(&self, disabled: bool, cx: &App) -> AnyElement {
        Select::new(&self.picker)
            .accessibility_label(tr(cx, "instances.create.destination"))
            .menu_width(rems(24.))
            .disabled(disabled)
            .into_any_element()
    }
    pub(crate) fn has_minecraft(&self) -> bool {
        !self.roots.is_empty()
    }

    pub(crate) fn selected(&self, cx: &App) -> Option<MinecraftRoot> {
        let selected = self.picker.read(cx).selected_value()?;
        self.roots
            .iter()
            .find(|root| selected.as_ref() == root.id().to_string())
            .cloned()
    }

    pub(crate) fn configure(
        &mut self,
        settings: Option<&SettingsSnapshot>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let roots: Vec<_> = settings
            .into_iter()
            .flat_map(SettingsSnapshot::minecraft_roots)
            .cloned()
            .collect();
        self.configure_choices(roots, window, cx);
    }

    fn configure_choices(&mut self, roots: Vec<MinecraftRoot>, window: &mut Window, cx: &mut App) {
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

#[cfg(test)]
#[path = "../../../../tests/apps/frontend/src/modpacks/destination.rs"]
mod tests;
