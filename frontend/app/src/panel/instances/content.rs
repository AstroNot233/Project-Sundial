// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::instance_model::{Instance, InstanceId};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    Button, Context, Disableable, Input, IntoElement, Label, Sizable, Window, h_flex,
};

use crate::{discover::InstanceChoice, i18n::tr};

use super::super::RootView;

/// Opens the content view for one instance; the shell decides where it appears.
pub(in crate::panel) type OpenInstanceContent =
    fn(&mut RootView, InstanceId, &mut Window, &mut Context<'_, RootView>);

impl RootView {
    /// Hands Discover the instances its install list can target.
    pub(in crate::panel) fn sync_content_destinations(&self, cx: &mut Context<'_, Self>) {
        self.sync_modpack_context(cx);
        let choices = self
            .instances
            .entries()
            .filter_map(content_choice)
            .collect::<Vec<_>>();
        let service = self
            .paths
            .clone()
            .map(|paths| self.content_client.bind(paths));
        self.discover.update(cx, |view, cx| {
            view.set_instance_choices(choices, service, cx)
        });
    }

    pub(in crate::panel) fn content_instance_entry(&self, id: InstanceId) -> Option<&Instance> {
        self.instances
            .entries()
            .find(|instance| instance.id() == id)
    }

    pub(super) fn instance_content_button(
        &self,
        instance: &Instance,
        open: OpenInstanceContent,
        cx: &Context<'_, Self>,
    ) -> Option<Button> {
        instance.content_instance()?;
        let directory = instance.location().directory();
        let id = instance.id();
        Some(
            Button::new(axlauncher_ui::ElementId::Name(
                format!("instance-content-{}", directory.display()).into(),
            ))
            .label(tr(cx, "instances.content"))
            .small()
            .disabled(self.paths.is_none())
            .on_click(cx.listener(move |view, _, window, cx| open(view, id, window, cx))),
        )
    }

    pub(super) fn offline_player(&self, cx: &axlauncher_ui::App) -> impl IntoElement + use<> {
        h_flex()
            .gap_3()
            .child(Label::new(tr(cx, "instances.offline-player")).text_sm())
            .child(
                Input::new(&self.player_input)
                    .id("offline-player-name")
                    .aria_label(tr(cx, "instances.offline-player"))
                    .w_48(),
            )
    }
}

/// An instance can take catalog content once it has a content folder and a game version.
fn content_choice(entry: &Instance) -> Option<InstanceChoice> {
    let instance = entry.content_instance()?;
    let version = entry.game()?.base()?.to_string();
    let kind = super::loader_kind(entry);
    Some(InstanceChoice {
        instance,
        name: entry.name().to_owned(),
        loader_kind: kind.to_owned(),
        loader: super::loader_label(kind),
        version,
    })
}
