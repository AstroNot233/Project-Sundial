// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The bottom-bar biome cluster: highlight switch and the grouped picker.

use super::{
    Lab,
    biomes::{BIOMES, Biome, Category, in_dimension},
    highlight::Tint,
    pickers::dimension_label,
};
use crate::i18n::tr;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, Anchor, AnyElement, CheckboxState, Context, DesignIcon, IconName, Label,
    QuietSwitch, ScrollableElement, SurfaceLevels, Window, div, h_flex, img, px, quiet_checkbox,
    quiet_popover_at, secondary_button, text_input, v_flex,
};
use std::collections::BTreeSet;

/// Biome IDs the user picked, kept across dimension switches.
#[derive(Default)]
pub(super) struct Highlight {
    pub enabled: bool,
    pub selected: BTreeSet<u8>,
    pub open_groups: BTreeSet<usize>,
}

fn matching(category: Category, query: &str, cx: &axlauncher_ui::App) -> Vec<Biome> {
    BIOMES
        .iter()
        .filter(|b| b.category == category)
        .filter(|b| query.is_empty() || tr(cx, b.key).to_lowercase().contains(query))
        .copied()
        .collect()
}

enum Bulk {
    All,
    Invert,
    Clear,
}

impl Lab {
    /// Pushes the current selection to the cached rasters.
    pub(super) fn apply_tint(&mut self, cx: &mut Context<'_, Self>) {
        let selected = in_dimension(self.dimension)
            .map(|biome| biome.id)
            .filter(|id| self.highlight.selected.contains(id))
            .collect::<Vec<_>>();
        let tint = self
            .highlight
            .enabled
            .then(|| Tint::new(selected, self.dimension))
            .flatten();
        self.tiles.set_tint(tint, cx);
        self.request_sharp(cx);
        cx.notify();
    }

    fn set_highlight(&mut self, enabled: bool, cx: &mut Context<'_, Self>) {
        let first = in_dimension(self.dimension).next().map(|biome| biome.id);
        let none_here =
            in_dimension(self.dimension).all(|b| !self.highlight.selected.contains(&b.id));
        if let Some(first) = first.filter(|_| enabled && none_here) {
            self.highlight.selected.insert(first);
        }
        self.highlight.enabled = enabled;
        self.apply_tint(cx);
    }

    fn bulk_biomes(&mut self, action: &Bulk, cx: &mut Context<'_, Self>) {
        let selected = &mut self.highlight.selected;
        match action {
            Bulk::All => selected.extend(BIOMES.iter().map(|b| b.id)),
            Bulk::Clear => selected.clear(),
            Bulk::Invert => {
                let next = BIOMES
                    .iter()
                    .map(|b| b.id)
                    .filter(|id| !selected.contains(id));
                *selected = next.collect();
            }
        }
        self.highlight.enabled = !self.highlight.selected.is_empty();
        self.apply_tint(cx);
    }

    fn pick_biome(&mut self, biome: Biome, window: &mut Window, cx: &mut Context<'_, Self>) {
        let added = self.highlight.selected.insert(biome.id);
        if !added {
            self.highlight.selected.remove(&biome.id);
        }
        self.highlight.enabled = !self.highlight.selected.is_empty();
        let home = biome.category.dimension();
        if added && home != self.dimension {
            self.select_dimension(home, window, cx);
        }
        self.apply_tint(cx);
    }

    fn picker_title(&self, cx: &Context<'_, Self>) -> String {
        let selected = &self.highlight.selected;
        match selected.len() {
            0 => tr(cx, "seed-map.choose-biome").into(),
            1 => selected
                .first()
                .map(|id| tr(cx, super::biomes::biome(*id).1).to_owned())
                .unwrap_or_default(),
            count => tr(cx, "seed-map.selected-biomes").replace("{count}", &count.to_string()),
        }
    }

    pub(super) fn biome_cluster(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let switch = QuietSwitch::new(
            "map-biome-enabled",
            tr(cx, "seed-map.biome-highlight"),
            self.highlight.enabled,
        )
        .on_change(cx.listener(|this, enabled, _, cx| this.set_highlight(*enabled, cx)));
        let pill = h_flex()
            .h(px(40.))
            .flex_shrink_0()
            .px(px(10.))
            .rounded_md()
            .border_1()
            .border_color(surfaces.border)
            .bg(surfaces.overlay)
            .text_xs()
            .font_weight(axlauncher_ui::FontWeight::BOLD)
            .child(div().flex().items_center().child(switch));
        let menu = self.biome_menu(window, cx);
        let trigger = secondary_button("map-biome-picker", false, cx)
            .w_full()
            .h(px(40.))
            .icon(DesignIcon::Layers)
            .label(self.picker_title(cx));
        let picker = quiet_popover_at(
            "map-biome-popover",
            trigger,
            Anchor::BottomLeft,
            false,
            cx,
            menu,
        );
        h_flex()
            .flex_1()
            .min_w(px(320.))
            .gap_2()
            .child(pill)
            .child(div().flex_1().min_w_0().child(picker))
            .into_any_element()
    }

    fn biome_menu(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> AnyElement {
        let count = tr(cx, "seed-map.biome-selection-count")
            .replace("{selected}", &self.highlight.selected.len().to_string())
            .replace("{total}", &BIOMES.len().to_string());
        let bulk = |id: &'static str, key: &'static str, action: Bulk, cx: &Context<'_, Self>| {
            secondary_button(id, false, cx)
                .label(tr(cx, key))
                .on_click(cx.listener(move |this, _, _, cx| this.bulk_biomes(&action, cx)))
        };
        let heading = h_flex()
            .justify_between()
            .gap_3()
            .child(
                v_flex()
                    .child(
                        Label::new(tr(cx, "seed-map.choose-biome"))
                            .font_weight(axlauncher_ui::FontWeight::BOLD),
                    )
                    .child(
                        Label::new(count)
                            .text_xs()
                            .text_color(cx.theme().muted_foreground),
                    ),
            )
            .child(
                h_flex()
                    .gap(px(2.))
                    .child(bulk("map-biome-all", "seed-map.select-all", Bulk::All, cx))
                    .child(bulk(
                        "map-biome-invert",
                        "seed-map.invert-selection",
                        Bulk::Invert,
                        cx,
                    ))
                    .child(bulk("map-biome-clear", "seed-map.clear", Bulk::Clear, cx)),
            );
        let search = text_input(&self.biome_search, false, cx)
            .id("map-biome-search")
            .prefix(axlauncher_ui::Icon::new(IconName::Search))
            .w_full();
        v_flex()
            .w(px(480.))
            .max_h(px(480.))
            .gap(px(10.))
            .child(heading)
            .child(search)
            .child(self.biome_groups(window, cx))
            .into_any_element()
    }

    fn biome_groups(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> AnyElement {
        let query = self.biome_search.read(cx).value().trim().to_lowercase();
        let mut list = v_flex()
            .id("map-biome-groups")
            .flex_1()
            .min_h_0()
            .gap_1()
            .overflow_y_scrollbar();
        let groups = Category::ALL
            .into_iter()
            .enumerate()
            .map(|(index, category)| (index, category, self.offered(category, &query, cx)))
            .filter(|(_, _, members)| !members.is_empty())
            .collect::<Vec<_>>();
        let empty = groups.is_empty();
        let searching = !query.is_empty();
        for (index, category, members) in groups {
            list = list.child(self.biome_group(index, category, &members, searching, window, cx));
        }
        if empty {
            list = list.child(
                Label::new(tr(cx, "seed-map.no-matching-biomes"))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            );
        }
        list.into_any_element()
    }

    /// Matching biomes of `category` that the selected release generates.
    fn offered(&self, category: Category, query: &str, cx: &axlauncher_ui::App) -> Vec<Biome> {
        let mut members = matching(category, query, cx);
        members.retain(|biome| self.biome_supported(biome.id, cx));
        members
    }

    fn biome_group(
        &self,
        index: usize,
        category: Category,
        members: &[Biome],
        searching: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let open = searching || self.highlight.open_groups.contains(&index);
        let chosen = members
            .iter()
            .filter(|b| self.highlight.selected.contains(&b.id))
            .count();
        let active = category.dimension() == self.dimension;
        let tag = div()
            .px_1p5()
            .rounded_sm()
            .text_xs()
            .border_1()
            .border_color(surfaces.border)
            .when(active, |tag| {
                tag.text_color(cx.theme().primary)
                    .border_color(cx.theme().primary)
            })
            .child(dimension_label(category.dimension(), cx));
        let header = h_flex()
            .id(("map-biome-group", index))
            .gap_2()
            .px_2()
            .py_1p5()
            .rounded_sm()
            .cursor_pointer()
            .hover(|row| row.bg(surfaces.raised))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_group(index, cx)))
            .child(
                axlauncher_ui::Icon::new(if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .size_3p5(),
            )
            .child(
                Label::new(tr(cx, category.label_key()))
                    .text_sm()
                    .font_weight(axlauncher_ui::FontWeight::BOLD),
            )
            .child(tag)
            .child(div().flex_1())
            .child(
                Label::new(format!("{chosen}/{}", members.len()))
                    .text_xs()
                    .text_color(cx.theme().muted_foreground),
            );
        let mut group = v_flex().id(("map-biome-group-body", index)).child(header);
        if open {
            group = group.child(self.biome_grid(members, window, cx));
        }
        group.into_any_element()
    }

    fn biome_grid(
        &self,
        members: &[Biome],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let mut grid = div().grid().grid_cols(2).gap(px(7.)).px_2().pb_2();
        for &biome in members {
            grid = grid.child(self.biome_option(biome, window, cx));
        }
        grid.into_any_element()
    }

    fn toggle_group(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        if !self.highlight.open_groups.remove(&index) {
            self.highlight.open_groups.insert(index);
        }
        cx.notify();
    }

    fn biome_option(
        &self,
        biome: Biome,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let state = if self.highlight.selected.contains(&biome.id) {
            CheckboxState::Checked
        } else {
            CheckboxState::Unchecked
        };
        let pick = cx.listener(move |this, _: &(), window, cx| this.pick_biome(biome, window, cx));
        let art = self.icons.biome(biome.id);
        h_flex()
            .id(("map-biome-option", usize::from(biome.id)))
            .gap_2()
            .min_w_0()
            .child(
                div()
                    .size(px(22.))
                    .flex_shrink_0()
                    .rounded_sm()
                    .border_1()
                    .border_color(axlauncher_ui::rgb(biome.color))
                    .overflow_hidden()
                    .when_some(art, |frame, art| frame.child(img(art).size_full())),
            )
            .child(
                quiet_checkbox(
                    ("map-biome", usize::from(biome.id)),
                    tr(cx, biome.key),
                    state,
                    false,
                    window,
                    cx,
                )
                .on_change(move |_, _, window, cx| pick(&(), window, cx)),
            )
            .into_any_element()
    }
}
