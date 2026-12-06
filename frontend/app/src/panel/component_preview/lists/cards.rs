// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    Context, DesignIcon, IconName, IntoElement, ListRowKind, card_art, card_body, card_footer,
    filled_icon_button, gallery_badge, gallery_body, gallery_cover, gallery_favorite, h_flex,
    instance_card, launch_button, list_icon_button, list_meta, list_meta_line, list_title,
    new_instance_card, tag, v_flex,
};

use super::super::{ComponentPreview, tr};
use super::INSTANCES;

impl ComponentPreview {
    pub(in super::super) fn render_cards(
        &self,
        cx: &Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        h_flex()
            .flex_wrap()
            .gap_3()
            .children(
                INSTANCES
                    .iter()
                    .take(2)
                    .enumerate()
                    .map(|(index, instance)| self.instance_grid_card(index, instance, cx)),
            )
            .child(self.gallery_card(cx))
            .child(new_instance_card(
                "preview-card-new",
                tr(cx, "component-preview.new-instance"),
                cx,
            ))
    }

    fn gallery_card(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let instance = &INSTANCES[2];
        let cover = gallery_cover(cx)
            .child(gallery_badge(cx).child(DesignIcon::Box))
            .child(gallery_favorite(
                "preview-gallery-favorite",
                tr(cx, "component-preview.favorites"),
                cx,
            ));
        instance_card("preview-gallery-card", false, cx)
            .child(cover)
            .child(
                gallery_body()
                    .child(list_title(
                        ListRowKind::Instance,
                        tr(cx, instance.name),
                        false,
                        cx,
                    ))
                    .child(
                        list_meta_line()
                            .child(list_meta(
                                Some(DesignIcon::Layers.into()),
                                instance.loader,
                                cx,
                            ))
                            .child(list_meta(None, instance.version, cx)),
                    )
                    .child(
                        h_flex().w_full().justify_end().gap_2p5().child(
                            launch_button("preview-gallery-launch", false, true, false, cx)
                                .label(tr(cx, "instances.launch")),
                        ),
                    ),
            )
    }

    fn instance_grid_card(
        &self,
        index: usize,
        instance: &super::PreviewInstance,
        cx: &Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let selected = self.lists.selected_row == index;
        let header = h_flex()
            .w_full()
            .items_start()
            .justify_between()
            .child(card_art(cx).child(DesignIcon::Box))
            .child(list_icon_button(
                ("preview-card-favorite", index),
                ListRowKind::Content,
                IconName::Star,
                tr(cx, "component-preview.favorites"),
                cx,
            ));
        let meta =
            list_meta_line()
                .child(list_meta(
                    Some(DesignIcon::Layers.into()),
                    instance.loader,
                    cx,
                ))
                .child(list_meta(None, instance.version, cx))
                .children(instance.tag.map(|(kind, label)| {
                    tag(("preview-card-tag", index), kind, tr(cx, label), cx)
                }));
        instance_card(("preview-card", index), selected, cx)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.lists.selected_row = index;
                cx.notify();
            }))
            .child(
                card_body().child(header).child(
                    v_flex()
                        .gap_1()
                        .child(list_title(
                            ListRowKind::Instance,
                            tr(cx, instance.name),
                            false,
                            cx,
                        ))
                        .child(meta),
                ),
            )
            .child(
                card_footer(cx)
                    .child(filled_icon_button(
                        ("preview-card-more", index),
                        IconName::Ellipsis,
                        tr(cx, "component-preview.context-menu"),
                        true,
                        cx,
                    ))
                    .child(
                        launch_button(("preview-card-launch", index), selected, true, false, cx)
                            .label(tr(cx, "instances.launch")),
                    ),
            )
    }
}
