// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::rc::Rc;

use axlauncher_core::desktop::content::ProjectRef;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    App, Button, Context, Disableable, Input, IntoElement, Label, Notification, Sizable,
    WeakEntity, Window, WindowExt, h_flex, v_flex,
};

use crate::{
    content_cart::{self, ReviewRequest},
    i18n::tr,
};

use super::ContentIndexDebug;

impl ContentIndexDebug {
    pub(super) fn cart_entry(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let label = tr(cx, "content-cart.project-reference");
        let disabled = self.mutation_disabled();
        v_flex().gap_1().child(Label::new(label).text_sm()).child(
            h_flex()
                .gap_2()
                .min_w_0()
                .child(
                    Input::new(&self.cart_project)
                        .small()
                        .disabled(disabled)
                        .accessibility_id("content-cart-project"),
                )
                .child(
                    Button::new("content-cart-review")
                        .label(tr(cx, "content-cart.review"))
                        .small()
                        .outline()
                        .disabled(disabled)
                        .on_click(
                            cx.listener(|panel, _, window, cx| panel.review_cart(window, cx)),
                        ),
                ),
        )
    }

    fn review_cart(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((service, instance)) = self.selection() else {
            return;
        };
        if self.mutation_disabled() {
            self.explain_block(window, cx);
            return;
        }
        let value = self.cart_project.read(cx).value();
        let Some(project) = ProjectRef::parse(value.trim()) else {
            window.push_notification(
                Notification::error(tr(cx, "content-cart.project-invalid")),
                cx,
            );
            return;
        };
        let name = self
            .choices
            .iter()
            .find(|choice| &choice.instance == instance)
            .map_or_else(
                || tr(cx, "content-index.instance"),
                |choice| choice.label.as_ref(),
            );
        let request = ReviewRequest {
            service: service.clone(),
            instance: instance.clone(),
            roots: vec![project],
        };
        let weak = cx.weak_entity();
        let expected = instance.clone();
        let installed = Rc::new(move |revision, cx: &mut App| {
            Self::finish_cart(&weak, &expected, revision, cx);
        });
        content_cart::open(request, name, self.ui.clone(), installed, window, cx);
    }

    fn finish_cart(
        panel: &WeakEntity<Self>,
        expected: &axlauncher_core::desktop::content::ContentInstance,
        revision: u64,
        cx: &mut App,
    ) {
        if let Err(error) = panel.update(cx, |panel, cx| panel.reload_cart(expected, revision, cx))
        {
            tracing::debug!(%error, "content panel closed after installation");
        }
    }

    fn reload_cart(
        &mut self,
        expected: &axlauncher_core::desktop::content::ContentInstance,
        revision: u64,
        cx: &mut Context<'_, Self>,
    ) {
        if self.instance.as_ref() != Some(expected) {
            return;
        }
        self.terminal = None;
        self.reload(revision, cx);
    }
}
