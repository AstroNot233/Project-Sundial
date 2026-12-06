// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The content page of one instance and its route into Discover.

use axlauncher_core::desktop::instance_model::{Instance, InstanceId};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, Button, Context, IntoElement, Label, Window, h_flex, secondary_button, v_flex,
};

use crate::{discover::InstanceSearch, i18n::tr};

use super::{Page, RootView};

impl RootView {
    pub(in crate::panel) fn show_instance_content(
        &mut self,
        id: InstanceId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.navigate(Page::InstanceContent(id), window, cx);
    }

    pub(super) fn render_instance_content(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let back = secondary_button("instance-content-back", false, cx)
            .label(tr(cx, "instances.content-back"))
            .on_click(
                cx.listener(|view, _, window, cx| view.navigate(Page::Instances, window, cx)),
            );
        let instance = self
            .content_instance()
            .and_then(|id| self.content_instance_entry(id));
        let header = h_flex().gap_3().child(back);
        match instance {
            Some(instance) => v_flex()
                .gap_4()
                .child(
                    header
                        .child(Label::new(instance.name().to_owned()))
                        .children(self.add_instance_content(instance, cx)),
                )
                .child(self.content_index.clone())
                .into_any_element(),
            None => v_flex()
                .gap_4()
                .child(header)
                .child(Label::new(tr(cx, "content-index.no-instance")))
                .into_any_element(),
        }
    }

    fn add_instance_content(&self, entry: &Instance, cx: &Context<'_, Self>) -> Option<Button> {
        let instance = entry.content_instance()?;
        entry.game()?.base()?;
        let service = self.content_client.bind(self.paths.clone()?);
        let name = entry.name().to_owned();
        Some(
            secondary_button("instance-add-content", false, cx)
                .label(tr(cx, "content-cart.add-content"))
                .on_click(cx.listener(move |view, _, window, cx| {
                    let source =
                        InstanceSearch::new(instance.clone(), name.clone(), service.clone());
                    view.discover_instance(source, window, cx);
                })),
        )
    }

    fn discover_instance(
        &mut self,
        source: Option<InstanceSearch>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(source) = source else {
            return;
        };
        self.navigate(Page::Discover, window, cx);
        self.discover
            .update(cx, |view, cx| view.open_instance(source, window, cx));
    }
}
