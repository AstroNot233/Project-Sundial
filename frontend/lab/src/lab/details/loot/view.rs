// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The loot tab's rows: item art, names, enchantments, effects and sources.

use super::super::labels::{enchantment_level, enchantment_name};
use super::{
    super::{Inspector, labels},
    Shown,
};
use crate::i18n::{language, tr};
use crate::lab::items::Items;
use axlauncher_core::desktop::seed_map::structure::loot::LootItem;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Context, DesignIcon, Label, SurfaceLevels, compact_select,
    h_flex, img, px, secondary_button, v_flex,
};

const ICON_SIDE: f32 = 32.;

impl Inspector {
    pub(in crate::lab::details) fn loot_tab(&self, cx: &Context<'_, Self>) -> AnyElement {
        let mut tab = v_flex().gap_3().text_sm();
        let Some(select) = self
            .loot
            .select
            .as_ref()
            .filter(|_| self.containers().next().is_some())
        else {
            return tab
                .child(Label::new(tr(cx, "seed-map.details.no-loot")))
                .into_any_element();
        };
        tab = tab.child(
            compact_select(select, false, cx)
                .id("structure-container")
                .w_full(),
        );
        if self.loot.busy {
            tab = tab.child(Label::new(tr(cx, "seed-map.details.loading")));
        }
        if self.loot.failed {
            tab = tab
                .child(Label::new(tr(cx, "seed-map.details.failed")))
                .child(
                    secondary_button("structure-loot-retry", false, cx)
                        .label(tr(cx, "seed-map.details.retry"))
                        .on_click(cx.listener(|this, _, _, cx| this.load_loot(cx))),
                );
        }
        let Some(shown) = &self.loot.shown else {
            return tab.into_any_element();
        };
        tab.children(self.shown_loot(shown, cx)).into_any_element()
    }

    /// Notices, item rows and the copy button for a fetched result.
    fn shown_loot(&self, shown: &Shown, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let muted = cx.theme().muted_foreground;
        let mut parts = Vec::new();
        if shown.loot.estimated {
            let note = Label::new(tr(cx, "seed-map.details.estimated-loot"));
            parts.push(note.text_xs().text_color(muted).into_any_element());
        }
        if !shown.loot.supported {
            parts.push(small(tr(cx, "seed-map.details.no-loot")));
        }
        if shown.loot.truncated {
            parts.push(small(tr(cx, "seed-map.details.loot-truncated")));
        }
        if !shown.loot.unresolved_tables.is_empty() {
            let tables = shown.loot.unresolved_tables.iter();
            let tables = tables.map(|table| small(labels::table(table, cx)));
            let heading = Label::new(tr(cx, "seed-map.details.unresolved"));
            parts.push(
                v_flex()
                    .child(heading)
                    .children(tables.collect::<Vec<_>>())
                    .into_any_element(),
            );
        }
        let items = self.items(cx);
        let rows = shown.items.iter().enumerate();
        parts.extend(
            rows.map(|(index, (item, source))| self.loot_row(index, item, *source, &items, cx)),
        );
        if shown.loot.supported {
            parts.push(self.copy_button(cx));
        }
        parts
    }

    fn copy_button(&self, cx: &Context<'_, Self>) -> AnyElement {
        let key = if self.loot.copied {
            "seed-map.details.copied"
        } else {
            "seed-map.details.copy"
        };
        h_flex()
            .child(
                secondary_button("structure-copy-loot", false, cx)
                    .icon(DesignIcon::ClipboardCopy)
                    .label(tr(cx, key))
                    .on_click(cx.listener(|this, _, _, cx| this.copy_loot(cx))),
            )
            .into_any_element()
    }

    fn loot_row(
        &self,
        index: usize,
        item: &LootItem,
        source: Option<u32>,
        items: &Items,
        cx: &App,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let lang = language(cx);
        let name = items.name(&item.id, lang);
        let name = if name.is_empty() {
            tr(cx, "seed-map.names.unknown-item").to_owned()
        } else {
            name
        };
        let enchantments = item.enchantments.iter().enumerate();
        let enchantments = enchantments.map(|(slot, enchantment)| {
            let text = tr(cx, "seed-map.details.enchantment-level")
                .replace("{name}", &enchantment_name(&enchantment.id, items, cx))
                .replace("{level}", &enchantment_level(enchantment.level, items, cx));
            Label::new(text)
                .id(format!("loot-enchantment-{index}-{slot}"))
                .text_xs()
                .text_color(muted)
                .into_any_element()
        });
        let effect = item.effect.as_deref().map(|effect| {
            Label::new(labels::effect_text(effect, item.duration, items, cx))
                .text_xs()
                .into_any_element()
        });
        let source = source
            .and_then(|id| self.containers().find(|c| c.id == id))
            .map(|container| {
                let text = tr(cx, "seed-map.details.loot-source")
                    .replace("{container}", &self.container_label(container, cx));
                Label::new(text)
                    .text_xs()
                    .text_color(muted)
                    .into_any_element()
            });
        h_flex()
            .id(("structure-loot", index))
            .items_start()
            .gap_2()
            .py_2()
            .border_b_1()
            .border_color(SurfaceLevels::current(cx).border)
            .when_some(items.icon(&item.id), |row, icon| {
                row.child(img(icon).size(px(ICON_SIDE)).flex_shrink_0())
            })
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        Label::new(format!("{name} ×{}", item.count))
                            .font_weight(axlauncher_ui::FontWeight::BOLD),
                    )
                    .children(enchantments.collect::<Vec<_>>())
                    .children(effect)
                    .children(source),
            )
            .into_any_element()
    }
}

pub(super) fn small(text: &str) -> AnyElement {
    Label::new(text.to_owned())
        .id(format!("loot-note-{text}"))
        .text_xs()
        .into_any_element()
}
