// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The tool list: search and filters, then one card per tool with its cover and Enter button.

use super::{COVER_HEIGHT, COVER_WIDTH, FILTER_WIDTH, LabHome, TOOLS, Tool, category_key};
use crate::i18n::tr;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, Context, IconName, IntoElement, Label, Render, ScrollableElement,
    SurfaceLevels, TagKind, Window, compact_select, div, h_flex, img, primary_button, px,
    search_input, secondary_button, square_icon_button, tag, v_flex,
};

impl LabHome {
    fn header(&self, cx: &Context<'_, Self>) -> AnyElement {
        let key = if TOOLS.len() == 1 {
            "lab.tool-count"
        } else {
            "lab.tool-count-plural"
        };
        v_flex()
            .child(
                Label::new(tr(cx, "lab.title"))
                    .text_2xl()
                    .font_weight(axlauncher_ui::FontWeight::BOLD),
            )
            .child(
                Label::new(tr(cx, key).replace("{count}", &TOOLS.len().to_string()))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            )
            .into_any_element()
    }

    fn filters(&self, cx: &Context<'_, Self>) -> AnyElement {
        h_flex()
            .flex_wrap()
            .gap_2()
            .child(
                div().flex_1().min_w(px(224.)).child(
                    search_input(&self.search, false, false, cx)
                        .id("lab-search")
                        .w_full(),
                ),
            )
            .child(
                div().w(px(FILTER_WIDTH)).child(
                    compact_select(&self.category, false, cx)
                        .id("lab-category")
                        .w_full(),
                ),
            )
            .child(
                div().w(px(FILTER_WIDTH)).child(
                    compact_select(&self.favorite_filter, false, cx)
                        .id("lab-favorites")
                        .w_full(),
                ),
            )
            .into_any_element()
    }

    fn card(&self, tool: Tool, cx: &Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let favorite = self.favorites.contains(&tool);
        let star_key = if favorite {
            "lab.favorite.remove"
        } else {
            "lab.favorite.add"
        };
        let star = square_icon_button(
            ("lab-favorite", tool as usize),
            IconName::Star,
            tr(cx, star_key),
            false,
            cx,
        )
        .when(favorite, |star| star.text_color(cx.theme().primary))
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_favorite(tool, cx)));
        let cover = div()
            .id(("lab-cover", tool as usize))
            .flex_shrink_0()
            .w(px(COVER_WIDTH))
            .h(px(COVER_HEIGHT))
            .rounded_lg()
            .overflow_hidden()
            .bg(surfaces.raised)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.enter(tool, cx)))
            .when_some(self.cover.clone(), |cover, image| {
                cover.child(img(image).size_full())
            });
        let enter = primary_button(("lab-enter", tool as usize), false, cx)
            .icon(IconName::ChevronRight)
            .label(tr(cx, "lab.enter"))
            .on_click(cx.listener(move |this, _, _, cx| this.enter(tool, cx)));
        let body = self.card_body(tool, enter, cx);
        h_flex()
            .id(("lab-tool", tool as usize))
            .relative()
            .items_end()
            .gap_4()
            .p_4()
            .rounded_lg()
            .border_1()
            .border_color(surfaces.border)
            .bg(surfaces.card)
            .child(cover)
            .child(body)
            .child(div().absolute().top(px(16.)).right(px(16.)).child(star))
            .into_any_element()
    }

    fn card_body(
        &self,
        tool: Tool,
        enter: axlauncher_ui::Button,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        v_flex()
            .flex_1()
            .min_w_0()
            .child(
                Label::new(tr(cx, tool.title_key()))
                    .text_lg()
                    .font_weight(axlauncher_ui::FontWeight::BOLD)
                    .truncate(),
            )
            .child(
                Label::new(tr(cx, tool.description_key()))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(div().flex_1())
            .child(
                h_flex()
                    .pt_4()
                    .justify_between()
                    .child(tag(
                        ("lab-tag", tool as usize),
                        TagKind::Neutral,
                        tr(cx, category_key(Some(tool.category()))),
                        cx,
                    ))
                    .child(enter),
            )
            .into_any_element()
    }

    fn list(&self, cx: &Context<'_, Self>) -> AnyElement {
        let tools = self.visible(cx);
        if tools.is_empty() {
            return self.empty(cx);
        }
        v_flex()
            .gap_3()
            .children(
                tools
                    .into_iter()
                    .map(|tool| self.card(tool, cx))
                    .collect::<Vec<_>>(),
            )
            .into_any_element()
    }

    fn empty(&self, cx: &Context<'_, Self>) -> AnyElement {
        let no_favorites = self.favorite_filter(cx) == super::FavoriteFilter::Favorite
            && self.favorites.is_empty();
        let key = if no_favorites {
            "lab.no-favorites"
        } else {
            "lab.no-results"
        };
        Label::new(tr(cx, key))
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .into_any_element()
    }

    /// The tool page with a way back to the list.
    fn tool_page(&self, cx: &Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let back = secondary_button("lab-back", false, cx)
            .icon(IconName::ArrowLeft)
            .label(tr(cx, "lab.back"))
            .on_click(cx.listener(|this, _, _, cx| this.back(cx)));
        v_flex()
            .size_full()
            .min_h_0()
            .child(
                h_flex()
                    .flex_shrink_0()
                    .px_4()
                    .pt_3()
                    .bg(surfaces.floor)
                    .child(back),
            )
            .child(div().flex_1().min_h_0().child(self.seed_map.clone()))
            .into_any_element()
    }
}

impl Render for LabHome {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        if self.tool.is_some() {
            return self.tool_page(cx);
        }
        v_flex()
            .id("lab-home")
            .size_full()
            .min_h_0()
            .gap_6()
            .p_6()
            .bg(SurfaceLevels::current(cx).floor)
            .overflow_y_scrollbar()
            .child(self.header(cx))
            .child(self.filters(cx))
            .child(self.list(cx))
            .into_any_element()
    }
}
