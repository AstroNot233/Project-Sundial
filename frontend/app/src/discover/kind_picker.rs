// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The project type filter and its localized choices.

use axlauncher_core::desktop::content_catalog::{ProjectKind, Provider};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    App, Context, Entity, IndexPath, IntoElement, Label, Select, SelectEvent, SelectItem,
    SelectState, SharedString, Sizable, Window, v_flex,
};

use super::{Discover, Mode, tr};

pub(super) type KindPicker = Entity<SelectState<Vec<KindOption>>>;

#[derive(Clone)]
pub(super) struct KindOption(Option<ProjectKind>, &'static str);

impl SelectItem for KindOption {
    type Value = Option<ProjectKind>;

    fn title(&self) -> SharedString {
        self.1.into()
    }

    fn value(&self) -> &Self::Value {
        &self.0
    }
}

impl Discover {
    pub(super) fn new_kind_picker(
        provider: Provider,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> KindPicker {
        let options = kind_options(provider, cx);
        let picker = cx.new(|cx| SelectState::new(options, Some(IndexPath::new(0)), window, cx));
        cx.subscribe_in(&picker, window, Self::kind_confirmed)
            .detach();
        picker
    }

    pub(crate) fn refresh_kind_picker(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let options = kind_options(self.provider, cx);
        self.kind_picker.update(cx, |picker, cx| {
            picker.set_items(options, window, cx);
        });
        if self.kind_picker.read(cx).selected_value().is_some() {
            return;
        }
        self.kind_picker.update(cx, |picker, cx| {
            picker.set_selected_value(&None, window, cx)
        });
    }

    pub(super) fn kind(&self, cx: &App) -> Option<ProjectKind> {
        self.kind_picker
            .read(cx)
            .selected_value()
            .copied()
            .flatten()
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

    pub(super) fn render_kind_picker(&self, cx: &App) -> impl IntoElement + use<> {
        let label = tr(cx, "discover.kind.label");
        v_flex().gap_1().child(Label::new(label).text_sm()).child(
            Select::new(&self.kind_picker)
                .id("catalog-kind")
                .accessibility_label(label)
                .small()
                .w_48(),
        )
    }
}

fn kind_options(provider: Provider, cx: &App) -> Vec<KindOption> {
    std::iter::once(KindOption(None, tr(cx, "discover.kind.all")))
        .chain(
            ProjectKind::for_provider(provider)
                .map(|kind| KindOption(Some(kind), kind_label(kind, cx))),
        )
        .collect()
}

pub(super) fn kind_names(kinds: &[ProjectKind], cx: &App) -> Option<String> {
    (!kinds.is_empty()).then(|| {
        kinds
            .iter()
            .map(|kind| kind_label(*kind, cx))
            .collect::<Vec<_>>()
            .join(tr(cx, "discover.list-separator"))
    })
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
