// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::settings::{MinecraftRoot, SettingsSnapshot};
use axlauncher_ui::component::IndexPath;
use axlauncher_ui::{
    AnyElement, App, AppContext, Context, ElementId, Entity, IntoElement, SearchableVec, Select,
    SelectItem, SelectState, SharedString, Window, rems,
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

    pub(crate) fn render(&self, id: impl Into<ElementId>, disabled: bool, cx: &App) -> AnyElement {
        self.control(disabled, cx).id(id).into_any_element()
    }

    pub(super) fn render_catalog(&self, id: impl Into<ElementId>, cx: &App) -> AnyElement {
        self.render(id, !self.has_minecraft(), cx)
    }

    fn control(&self, disabled: bool, cx: &App) -> Select<SearchableVec<Choice>> {
        Select::new(&self.picker)
            .accessibility_label(tr(cx, "instances.create.destination"))
            .menu_width(rems(24.))
            .disabled(disabled)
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

    pub(crate) fn select(&self, root: &MinecraftRoot, window: &mut Window, cx: &mut App) -> bool {
        if !self.roots.contains(root) {
            return false;
        }
        self.picker.update(cx, |picker, cx| {
            picker.set_selected_value(&SharedString::from(root.id().to_string()), window, cx)
        });
        true
    }

    pub(crate) fn refresh_labels(&self, window: &mut Window, cx: &mut App) {
        self.picker.update(cx, |picker, cx| {
            picker.set_items(choices(&self.roots, cx), window, cx);
        });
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

    pub(super) fn configure_choices(
        &mut self,
        roots: Vec<MinecraftRoot>,
        window: &mut Window,
        cx: &mut App,
    ) {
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

    pub(super) fn observe<View: 'static>(&self, cx: &mut Context<'_, View>) {
        cx.observe(&self.picker, |_, _, cx| cx.refresh_windows())
            .detach();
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
#[path = "../../../../tests/frontend/app/src/modpacks/destination.rs"]
mod tests;
