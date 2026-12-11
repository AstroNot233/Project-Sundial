// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    CheckboxState, Context, DesignIcon, IconName, IntoElement, ListColumn, ListRowKind,
    QuietSwitch, QuietTabs, TagKind, Window, add_button, breadcrumb, breadcrumb_item,
    category_chip, detail_header_surface, detail_header_title, detail_toolbar_surface,
    filled_icon_button, h_flex, list_action_spacer, list_actions, list_art, list_badge, list_cell,
    list_description, list_header, list_header_cell, list_icon_button, list_meta, list_meta_line,
    list_primary, list_row, list_stat, list_stat_line, list_title, list_update_icon, list_version,
    play_button, quiet_row_checkbox, search_input, secondary_button, tag, tonal_button, v_flex,
};

use super::super::{ComponentPreview, tr};

const CONTENT: [(&str, &str, &str, &str); 3] = [
    (
        "Sodium",
        "CaffeineMC",
        "0.6.13",
        "sodium-fabric-0.6.13+mc1.21.6.jar",
    ),
    (
        "Iris Shaders",
        "coderbot",
        "1.8.12",
        "iris-fabric-1.8.12+mc1.21.6.jar",
    ),
    (
        "Lithium",
        "CaffeineMC",
        "0.16.2",
        "lithium-fabric-0.16.2+mc1.21.6.jar",
    ),
];

const RESOURCES: [(&str, &str, &str); 2] = [
    ("Sodium", "component-preview.sodium-summary", "64.2M"),
    ("Lithium", "component-preview.lithium-summary", "41.5M"),
];

impl ComponentPreview {
    pub(in super::super) fn render_content_list(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let kind = ListRowKind::Content;
        let header = list_header(kind, cx)
            .child(list_cell(kind, ListColumn::Select))
            .child(list_cell(kind, ListColumn::Art))
            .child(list_header_cell(
                kind,
                ListColumn::Primary,
                tr(cx, "component-preview.name"),
                None,
                cx,
            ))
            .child(list_header_cell(
                kind,
                ListColumn::Version,
                tr(cx, "component-preview.versions"),
                None,
                cx,
            ))
            .child(list_header_cell(
                kind,
                ListColumn::Actions,
                tr(cx, "component-preview.actions"),
                None,
                cx,
            ));
        v_flex()
            .w_full()
            .overflow_hidden()
            .rounded_lg()
            .child(self.render_detail_header(cx))
            .child(self.render_detail_tools(cx))
            .child(header)
            .child(content_group_row(cx))
            .children(
                CONTENT
                    .iter()
                    .enumerate()
                    .map(|(index, entry)| self.content_row(index, *entry, window, cx)),
            )
    }

    fn render_detail_header(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let kind = ListRowKind::Resource;
        let title = detail_header_title(
            tr(cx, "component-preview.instance-survival"),
            [
                list_meta(Some(DesignIcon::Layers.into()), "Fabric 0.16.14", cx),
                list_meta(Some(DesignIcon::Clock.into()), "2h", cx),
            ],
            cx,
        );
        let tabs = QuietTabs::folder("preview-detail-tabs")
            .counted_tab(
                Some(DesignIcon::Package.into()),
                tr(cx, "component-preview.mods"),
                "71",
            )
            .tab(
                Some(IconName::FileText.into()),
                tr(cx, "component-preview.details"),
            )
            .selected_index(0);
        detail_header_surface(cx)
            .child(detail_breadcrumb(cx))
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .child(
                        h_flex()
                            .gap_3()
                            .child(filled_icon_button(
                                "preview-detail-back",
                                IconName::ChevronLeft,
                                tr(cx, "component-preview.back"),
                                true,
                                cx,
                            ))
                            .child(list_art(kind, cx).child(DesignIcon::Box))
                            .child(title),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                play_button("preview-detail-play", false, cx)
                                    .label(tr(cx, "component-preview.play")),
                            )
                            .child(filled_icon_button(
                                "preview-detail-more",
                                IconName::EllipsisVertical,
                                tr(cx, "component-preview.context-menu"),
                                false,
                                cx,
                            )),
                    ),
            )
            .child(tabs)
    }

    fn render_detail_tools(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        detail_toolbar_surface(cx)
            .child(
                h_flex()
                    .gap_2()
                    .child(search_input(&self.lists.content_search, false, false, cx).flex_1())
                    .child(
                        tonal_button("preview-browse-content", false, cx)
                            .icon(DesignIcon::Compass)
                            .label(tr(cx, "component-preview.browse")),
                    )
                    .child(
                        secondary_button("preview-refresh-content", false, cx)
                            .icon(IconName::RefreshCw)
                            .label(tr(cx, "content-index.refresh")),
                    ),
            )
            .child(
                h_flex()
                    .gap_0p5()
                    .child(category_chip(
                        "preview-content-all",
                        tr(cx, "component-preview.all"),
                        71,
                        true,
                        false,
                        cx,
                    ))
                    .child(category_chip(
                        "preview-content-mods",
                        tr(cx, "component-preview.mods"),
                        55,
                        false,
                        false,
                        cx,
                    ))
                    .child(category_chip(
                        "preview-content-duplicates",
                        tr(cx, "component-preview.duplicates"),
                        5,
                        false,
                        true,
                        cx,
                    )),
            )
    }

    fn content_row(
        &self,
        index: usize,
        (name, author, version, file): (&'static str, &'static str, &'static str, &'static str),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let kind = ListRowKind::Content;
        let enabled = self.lists.content_enabled[index];
        let checked = if self.lists.content_checked[index] {
            CheckboxState::Checked
        } else {
            CheckboxState::Unchecked
        };
        let title = list_title(kind, name, !enabled, cx).when(!enabled, |title| {
            title.child(list_badge(tr(cx, "component-preview.disabled"), cx))
        });
        let change = cx.listener(move |this, state: &CheckboxState, _, cx| {
            this.lists.content_checked[index] = *state == CheckboxState::Checked;
            cx.notify();
        });
        let checkbox = quiet_row_checkbox(
            ("preview-content-check", index),
            name,
            checked,
            false,
            window,
            cx,
        )
        .on_change(move |next, _, window, cx| change(&next, window, cx));
        list_row(
            ("preview-content-row", index),
            kind,
            index + 1,
            index == 1,
            cx,
        )
        .child(list_cell(kind, ListColumn::Select).child(checkbox))
        .child(list_art(kind, cx).child(DesignIcon::Package))
        .child(list_primary(kind, title).child(list_meta(None, author, cx)))
        .child(list_version(version, file, !enabled, cx))
        .child(
            list_actions(kind)
                .child(if index == 0 {
                    list_update_icon(DesignIcon::Download, cx)
                } else {
                    list_action_spacer()
                })
                .child(
                    QuietSwitch::new(("preview-content-enabled", index), name, enabled)
                        .hide_label()
                        .on_change(cx.listener(move |this, checked: &bool, _, cx| {
                            this.lists.content_enabled[index] = *checked;
                            cx.notify();
                        })),
                )
                .child(list_icon_button(
                    ("preview-content-more", index),
                    kind,
                    IconName::EllipsisVertical,
                    tr(cx, "component-preview.context-menu"),
                    cx,
                )),
        )
    }

    pub(in super::super) fn render_resources(
        &self,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        v_flex().w_full().overflow_hidden().rounded_lg().children(
            RESOURCES
                .iter()
                .enumerate()
                .map(|(index, entry)| self.resource_row(index, *entry, cx)),
        )
    }

    fn resource_row(
        &self,
        index: usize,
        (name, summary, downloads): (&'static str, &'static str, &'static str),
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let kind = ListRowKind::Resource;
        let added = self.lists.resources_added[index];
        let title = list_title(kind, name, false, cx).child(tag(
            ("preview-resource-source", index),
            TagKind::Source,
            "Modrinth",
            cx,
        ));
        let heading = h_flex().w_full().justify_between().child(title).child(
            add_button(("preview-resource-add", index), index == 1, added, cx)
                .label(super::super::add_label(added, cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.lists.resources_added[index] = !this.lists.resources_added[index];
                    cx.notify();
                })),
        );
        list_row(("preview-resource-row", index), kind, index, index == 1, cx)
            .child(list_art(kind, cx).child(DesignIcon::Package))
            .child(
                list_primary(kind, heading)
                    .child(list_description(tr(cx, summary), cx))
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .child(
                                list_meta_line()
                                    .child(tag(
                                        ("preview-resource-tag", index),
                                        TagKind::Primary,
                                        tr(cx, "component-preview.optimization"),
                                        cx,
                                    ))
                                    .child(tag(
                                        ("preview-resource-side", index),
                                        TagKind::Neutral,
                                        tr(cx, "component-preview.client"),
                                        cx,
                                    )),
                            )
                            .child(
                                list_stat_line()
                                    .child(list_stat(
                                        DesignIcon::Download,
                                        downloads,
                                        tr(cx, "component-preview.downloads"),
                                        cx,
                                    ))
                                    .child(list_meta(
                                        Some(DesignIcon::Clock.into()),
                                        tr(cx, "component-preview.updated"),
                                        cx,
                                    )),
                            ),
                    ),
            )
    }
}

fn content_group_row(cx: &Context<'_, ComponentPreview>) -> impl IntoElement + use<> {
    let kind = ListRowKind::Content;
    let title = list_title(kind, "Complementary Shaders - Reimagined", false, cx)
        .child(list_meta(None, "(5)", cx));
    list_row("preview-content-group", kind, 0, false, cx)
        .child(list_cell(kind, ListColumn::Select))
        .child(list_art(kind, cx).child(DesignIcon::Layers))
        .child(list_primary(kind, title).child(list_meta(
            None,
            tr(cx, "component-preview.group-summary"),
            cx,
        )))
        .child(
            list_actions(kind)
                .child(list_update_icon(DesignIcon::Download, cx))
                .child(list_icon_button(
                    "preview-content-group-open",
                    kind,
                    IconName::ChevronRight,
                    tr(cx, "component-preview.details"),
                    cx,
                )),
        )
}

fn detail_breadcrumb(cx: &Context<'_, ComponentPreview>) -> impl IntoElement + use<> {
    breadcrumb(
        [
            breadcrumb_item(
                "preview-crumb-library",
                tr(cx, "component-preview.dashboard"),
                false,
                cx,
            ),
            breadcrumb_item(
                "preview-crumb-instance",
                tr(cx, "component-preview.instance-survival"),
                true,
                cx,
            ),
        ],
        cx,
    )
}
