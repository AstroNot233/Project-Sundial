// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The inspector's actions, capability summary, overview facts, limits and identifiers.

use super::{Inspector, labels};
use crate::i18n::tr;
use axlauncher_core::desktop::seed_map::{
    Feature, Layout,
    structure::{Insight, Variant},
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Context, IconName, Label, SurfaceLevels, div, h_flex, v_flex,
};

/// The original's capability rows, in display order.
const CAPABILITIES: [(&str, &str); 7] = [
    ("variant", "seed-map.details.capability.variant"),
    ("projection", "seed-map.details.capability.projection"),
    ("volume", "seed-map.details.capability.volume"),
    ("containers", "seed-map.details.capability.containers"),
    ("complete", "seed-map.details.capability.complete"),
    (
        "absolute-height",
        "seed-map.details.capability.absolute-height",
    ),
    ("blocks", "seed-map.details.capability.blocks"),
];
const INCOMPLETE: [&str; 3] = [
    "partial_layout",
    "layout_unavailable",
    "piece_positions_unavailable",
];
/// Limits explained under every tab, with their notes.
const LIMIT_NOTES: [(&str, &str); 4] = [
    ("partial_layout", "seed-map.details.partial"),
    ("terrain_unverified", "seed-map.details.terrain"),
    (
        "piece_positions_unavailable",
        "seed-map.details.positions-unavailable",
    ),
    (
        "container_positions_approximate",
        "seed-map.details.estimated-containers",
    ),
];

fn supported(key: &str, layout: &Layout) -> bool {
    let insight = &layout.insight;
    let bounded = insight.pieces().filter(|piece| piece.bounded).count();
    match key {
        "variant" => insight.capabilities.variant,
        "projection" => bounded > 0,
        "volume" => !layout.parts.is_empty(),
        "containers" => insight.capabilities.containers,
        "complete" => {
            bounded > 0
                && bounded == insight.pieces().len()
                && !insight.truncated
                && !INCOMPLETE.iter().any(|limit| insight.has_limit(limit))
        }
        "blocks" => !layout.blocks.is_empty(),
        _ => false,
    }
}

fn flags(kind: Feature, variant: &Variant) -> Vec<&'static str> {
    [
        (
            kind == Feature::Village && variant.abandoned,
            "seed-map.details.abandoned",
        ),
        (
            kind == Feature::RuinedPortal && variant.giant,
            "seed-map.details.giant",
        ),
        (
            kind == Feature::RuinedPortal && variant.underground,
            "seed-map.details.underground",
        ),
        (
            kind == Feature::RuinedPortal && variant.air_pocket,
            "seed-map.details.air-pocket",
        ),
        (
            kind == Feature::Igloo && variant.basement,
            "seed-map.details.basement",
        ),
        (
            kind == Feature::Geode && variant.cracked,
            "seed-map.details.cracked",
        ),
    ]
    .into_iter()
    .filter_map(|(on, key)| on.then_some(key))
    .collect()
}

fn count(key: &'static str, count: usize, cx: &App) -> String {
    tr(cx, key).replace("{count}", &count.to_string())
}

fn summary_key(open: bool, on: bool) -> &'static str {
    match (open, on) {
        (true, true) => "seed-map.details.supported-features",
        (true, false) => "seed-map.details.unsupported-features",
        (false, true) => "seed-map.details.supported-count",
        (false, false) => "seed-map.details.unsupported-count",
    }
}

fn status_icon(on: bool) -> IconName {
    if on {
        IconName::CircleCheck
    } else {
        IconName::CircleX
    }
}

fn capability_names(rows: &[(bool, &'static str)], on: bool, cx: &App) -> Vec<&'static str> {
    let names = rows
        .iter()
        .filter(|(yes, _)| *yes == on)
        .map(|(_, label)| tr(cx, label));
    let names = names.collect::<Vec<_>>();
    if on && names.is_empty() {
        return vec![tr(cx, "seed-map.details.capability.none")];
    }
    names
}

/// Rotation, mirror and variant rows of the overview's definition list.
fn variant_facts(kind: Feature, variant: &Variant, insight: &Insight, cx: &App) -> Vec<AnyElement> {
    let muted = cx.theme().muted_foreground;
    let mut facts = Vec::new();
    if labels::has_rotation(kind) {
        let value = Label::new(labels::rotation(variant.rotation, cx)).into_any_element();
        facts.extend(fact(tr(cx, "seed-map.details.rotation").into(), value));
    }
    if labels::has_mirror(kind) {
        let value = Label::new(labels::mirror(variant.mirror, cx)).into_any_element();
        facts.extend(fact(tr(cx, "seed-map.details.mirror").into(), value));
    }
    let names = insight
        .pieces()
        .map(|piece| piece.name.clone())
        .collect::<Vec<_>>();
    if let Some((name, id)) = labels::variant(kind, variant, &names, cx) {
        let ids = id.map(|id| Label::new(id).text_xs().text_color(muted));
        let value = v_flex().min_w_0().child(Label::new(name)).children(ids);
        facts.extend(fact(
            tr(cx, "seed-map.details.variant").into(),
            value.into_any_element(),
        ));
    }
    facts
}

fn fact(term: String, value: AnyElement) -> [AnyElement; 2] {
    let id = format!("structure-fact-{term}");
    [Label::new(term).id(id).into_any_element(), value]
}

impl Inspector {
    /// The collapsible supported / not supported summary.
    pub(super) fn capabilities(&self, layout: &Layout, cx: &Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let rows = CAPABILITIES.map(|(key, label)| (supported(key, layout), label));
        let list = |on: bool| {
            let names = capability_names(&rows, on, cx);
            v_flex()
                .flex_1()
                .gap_1()
                .children(names.into_iter().map(|name| Label::new(name).id(name)))
        };
        v_flex()
            .rounded_lg()
            .border_1()
            .border_color(surfaces.border)
            .bg(surfaces.card)
            .text_xs()
            .overflow_hidden()
            .child(self.capability_summary(&rows, cx))
            .when(self.capabilities_open, |card| {
                card.child(
                    h_flex()
                        .gap_3()
                        .p_3()
                        .border_t_1()
                        .border_color(surfaces.border)
                        .child(list(true))
                        .child(list(false)),
                )
            })
            .into_any_element()
    }

    fn capability_summary(
        &self,
        rows: &[(bool, &'static str)],
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let open = self.capabilities_open;
        let column = |on: bool| {
            let total = rows.iter().filter(|(yes, _)| *yes == on).count();
            let key = summary_key(open, on);
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_1p5()
                .font_weight(axlauncher_ui::FontWeight::SEMIBOLD)
                .child(axlauncher_ui::Icon::new(status_icon(on)).size_3p5())
                .child(Label::new(count(key, total, cx)).id(key))
        };
        let chevron = if open {
            IconName::ChevronUp
        } else {
            IconName::ChevronDown
        };
        h_flex()
            .id("structure-capabilities")
            .gap_3()
            .p_3()
            .cursor_pointer()
            .hover(|row| row.bg(SurfaceLevels::current(cx).overlay))
            .on_click(cx.listener(|this, _, _, cx| {
                this.capabilities_open = !this.capabilities_open;
                cx.notify();
            }))
            .child(column(true))
            .child(column(false))
            .child(axlauncher_ui::Icon::new(chevron).size_4())
            .into_any_element()
    }

    pub(super) fn overview(&self, insight: &Insight, cx: &Context<'_, Self>) -> AnyElement {
        let kind = self.marker.kind;
        let facts = insight
            .variant()
            .map(|variant| variant_facts(kind, &variant, insight, cx))
            .unwrap_or_default();
        let mut lines = insight
            .variant()
            .map(|variant| flags(kind, &variant))
            .unwrap_or_default()
            .into_iter()
            .map(|key| tr(cx, key).to_owned())
            .collect::<Vec<_>>();
        if kind == Feature::EndCity && insight.pieces().any(|piece| piece.name.contains("ship")) {
            lines.push(tr(cx, "seed-map.details.ship").into());
        }
        if let Some(eyes) = insight.pieces().find_map(|piece| piece.eyes) {
            lines.push(count("seed-map.details.eyes", usize::from(eyes), cx));
        }
        lines.push(count("seed-map.details.pieces", insight.pieces().len(), cx));
        lines.push(count(
            "seed-map.details.containers",
            insight.containers().len(),
            cx,
        ));
        v_flex()
            .gap_3()
            .text_sm()
            .when(!facts.is_empty(), |tab| {
                tab.child(div().grid().grid_cols(2).gap_2().children(facts))
            })
            .children(
                lines
                    .into_iter()
                    .enumerate()
                    .map(|(index, line)| Label::new(line).id(("structure-fact", index))),
            )
            .into_any_element()
    }

    /// Notes for the engine's stated limits, then the technical identifiers.
    pub(super) fn footer(&self, insight: &Insight, cx: &Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let muted = cx.theme().muted_foreground;
        let mut notes = LIMIT_NOTES
            .iter()
            .filter(|(limit, _)| insight.has_limit(limit))
            .map(|(_, key)| tr(cx, key))
            .collect::<Vec<_>>();
        if insight.truncated {
            notes.push(tr(cx, "seed-map.details.truncated"));
        }
        let technical = h_flex()
            .id("structure-technical")
            .gap_1()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.technical_open = !this.technical_open;
                cx.notify();
            }))
            .child(
                axlauncher_ui::Icon::new(if self.technical_open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .size_3(),
            )
            .child(Label::new(tr(cx, "seed-map.details.technical-identifiers")));
        v_flex()
            .mt_4()
            .pt_3()
            .gap_2()
            .border_t_1()
            .border_color(surfaces.border)
            .text_xs()
            .text_color(muted)
            .children(notes.into_iter().map(|note| Label::new(note).id(note)))
            .child(technical)
            .when(self.technical_open, |footer| {
                footer.child(
                    Label::new(self.technical(insight))
                        .id("structure-technical-text")
                        .text_xs(),
                )
            })
            .into_any_element()
    }

    fn technical(&self, insight: &Insight) -> String {
        let pieces = insight.pieces().map(|piece| {
            serde_json::json!({
                "id": piece.id,
                "engineName": piece.name,
                "identifier": labels::piece_id(&piece.name, insight.variant().as_ref()),
            })
        });
        let value = serde_json::json!({
            "kind": format!("{:?}", self.marker.kind),
            "variant": insight.variant(),
            "pieces": pieces.collect::<Vec<_>>(),
            "containers": insight.containers().collect::<Vec<_>>(),
        });
        serde_json::to_string_pretty(&value).unwrap_or_default()
    }
}
