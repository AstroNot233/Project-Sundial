// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Mineral count and loot search results.

use super::{AreaPanel, Status, minerals::Tally as OreTally, search};
use crate::i18n::{language, tr};
use crate::panel::lab::ores::label_key;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Context, IntoElement, Label, SurfaceLevels, h_flex,
    secondary_button, v_flex,
};

pub(super) fn note(text: impl Into<String>, cx: &App) -> AnyElement {
    let text = text.into();
    Label::new(text.clone())
        .id(format!("area-note-{text}"))
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .into_any_element()
}

pub(super) fn small(text: impl Into<String>, cx: &App) -> AnyElement {
    let text = text.into();
    Label::new(text.clone())
        .id(format!("area-small-{text}"))
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .into_any_element()
}

fn table_row(
    id: usize,
    [name, value]: [String; 2],
    bold: bool,
    border: axlauncher_ui::Hsla,
) -> AnyElement {
    let weight = if bold {
        axlauncher_ui::FontWeight::SEMIBOLD
    } else {
        axlauncher_ui::FontWeight::NORMAL
    };
    h_flex()
        .id(("area-ore-row", id))
        .justify_between()
        .py_1()
        .border_b_1()
        .border_color(border)
        .text_sm()
        .font_weight(weight)
        .child(Label::new(name))
        .child(Label::new(value))
        .into_any_element()
}

/// An item with its count, then one indented line per enchantment.
fn item_text(
    item: &axlauncher_core::desktop::seed_map::structure::loot::LootItem,
    catalog: &crate::panel::lab::items::Items,
    lang: axlauncher_core::desktop::settings::LauncherLanguage,
    cx: &App,
) -> String {
    let mut text = format!("{} ×{}", catalog.name(&item.id, lang), item.count);
    for enchantment in &item.enchantments {
        let level = catalog
            .translate(&format!("enchantment.level.{}", enchantment.level), lang)
            .unwrap_or_else(|| enchantment.level.to_string());
        let path = enchantment.id.trim_start_matches("minecraft:");
        let name = catalog
            .translate(&format!("enchantment.minecraft.{path}"), lang)
            .unwrap_or_else(|| tr(cx, "seed-map.names.unknown-enchantment").to_owned());
        text.push_str(&format!("\n  {name} {level}"));
    }
    text
}

impl AreaPanel {
    /// The scan notice for results that are still growing or were cut short.
    fn state_note(&self, cx: &App) -> Option<AnyElement> {
        let key = match self.status {
            Status::Running => "seed-map.area.scanning",
            Status::Canceled | Status::Failed => "seed-map.area.incomplete",
            _ => return None,
        };
        Some(note(tr(cx, key), cx))
    }

    pub(super) fn ore_results(&self, tally: &OreTally, cx: &App) -> Vec<AnyElement> {
        let [low, high] = tally.range;
        let mut parts = vec![
            Label::new(format!("Y {low}…{high}"))
                .text_sm()
                .font_weight(axlauncher_ui::FontWeight::BOLD)
                .into_any_element(),
        ];
        parts.extend(self.state_note(cx));
        if tally.truncated {
            parts.push(note(tr(cx, "seed-map.area.partial"), cx));
        }
        let counts = tally.counts();
        if counts.is_empty() && self.status == Status::Complete {
            parts.push(note(tr(cx, "seed-map.area.no-ores"), cx));
        }
        if counts.is_empty() {
            return parts;
        }
        let border = SurfaceLevels::current(cx).border;
        let row = |id: usize, name: String, value: String, bold: bool| {
            table_row(id, [name, value], bold, border)
        };
        parts.push(row(
            0,
            tr(cx, "seed-map.area.mineral").into(),
            tr(cx, "seed-map.area.blocks").into(),
            true,
        ));
        for (index, (kind, count)) in counts.into_iter().enumerate() {
            parts.push(row(
                index + 1,
                tr(cx, label_key(kind)).into(),
                count.to_string(),
                false,
            ));
        }
        parts
    }

    pub(super) fn loot_results(
        &self,
        tally: &search::Tally,
        cx: &Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let snapshot = tr(cx, "seed-map.area.snapshot").replace("{query}", &tally.query);
        let mut parts = vec![
            Label::new(snapshot)
                .text_sm()
                .font_weight(axlauncher_ui::FontWeight::BOLD)
                .into_any_element(),
        ];
        parts.extend(self.state_note(cx));
        let checked = tr(cx, "seed-map.area.checked")
            .replace("{count}", &tally.containers.to_string())
            .replace("{unsupported}", &tally.unsupported.to_string())
            .replace("{failed}", &tally.failed.to_string());
        parts.push(small(checked, cx));
        if tally.unresolved {
            parts.push(small(tr(cx, "seed-map.area.missing"), cx));
        }
        if tally.truncated {
            parts.push(note(tr(cx, "seed-map.area.partial"), cx));
        }
        if tally.matches.is_empty() && self.status == Status::Complete {
            parts.push(note(tr(cx, "seed-map.area.no-loot"), cx));
        }
        parts.extend(
            tally
                .matches
                .iter()
                .enumerate()
                .map(|(index, found)| self.match_card(index, found, cx)),
        );
        parts
    }

    pub(super) fn match_card(
        &self,
        index: usize,
        found: &search::Match,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let catalog = self.catalog(cx);
        let lang = language(cx);
        let chest = tr(cx, "seed-map.area.container")
            .replace("{number}", &(found.container.id + 1).to_string());
        let title = format!("{} · {chest}", Self::feature_label(found.marker.kind, cx));
        let at = [found.container.x, found.container.z];
        let items = found.items.iter().enumerate().map(|(slot, item)| {
            Label::new(item_text(item, &catalog, lang, cx))
                .id(format!("area-match-item-{index}-{slot}"))
                .text_sm()
                .into_any_element()
        });
        v_flex()
            .id(("area-match", index))
            .gap_1()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(surfaces.border)
            .bg(surfaces.card)
            .child(
                Label::new(title)
                    .text_sm()
                    .font_weight(axlauncher_ui::FontWeight::BOLD),
            )
            .child(small(format!("X {} · Z {}", at[0], at[1]), cx))
            .when(found.estimated, |card| {
                card.child(small(tr(cx, "seed-map.area.estimated"), cx))
            })
            .when(found.position_estimated, |card| {
                card.child(small(tr(cx, "seed-map.area.position-estimated"), cx))
            })
            .children(items.collect::<Vec<_>>())
            .child(
                h_flex().child(
                    secondary_button(("area-locate", index), false, cx)
                        .label(tr(cx, "seed-map.area.locate"))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(super::AnalysisAction::Locate(at))
                        })),
                ),
            )
            .into_any_element()
    }
}
