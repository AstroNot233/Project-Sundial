// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Hovering a chest in the preview shows its predicted loot beside it, as the original card.

use super::{Request, fetch};
use crate::i18n::tr;
use crate::panel::lab::details::{Inspector, projection};
use axlauncher_core::desktop::seed_map::structure::loot::Loot;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, AppContext, Context, Label, MouseMoveEvent, Pixels, Point,
    SurfaceLevels, div, h_flex, img, px, rgb, v_flex,
};
use axlauncher_ui::{Hsla, RenderImage};
use std::sync::Arc;

/// The card shows the first three rows of a chest, nine slots each.
const SHOWN_ITEMS: usize = 27;
const SLOTS_PER_ROW: usize = 9;
const CARD_WIDTH: f32 = 272.;
const CARD_OFFSET: f32 = 16.;
const SLOT: f32 = 26.;
const SLOT_ICON: f32 = 24.;
const COUNT_TEXT: f32 = 9.;
const ANCHOR: u32 = 0xF2_5C_A8;

/// The chest under the pointer and where it is drawn in the preview.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::panel::lab::details) struct Hover {
    pub id: u32,
    pub at: Point<Pixels>,
}

impl Inspector {
    /// Tracks the chest under the pointer while no drag is in progress.
    pub(in crate::panel::lab::details) fn hover_chest(
        &mut self,
        event: &MouseMoveEvent,
        cx: &mut Context<'_, Self>,
    ) {
        let bounds = self.preview.get();
        let ratio = projection::WIDTH as f32 / f32::from(bounds.size.width).max(1.);
        let local = event.position - bounds.origin;
        let at = [f32::from(local.x) * ratio, f32::from(local.y) * ratio];
        let hit = self
            .layout
            .as_ref()
            .filter(|_| self.orbit.chests)
            .and_then(|layout| projection::chest_at(layout, self.orbit, at));
        let hover = hit.map(|id| Hover { id, at: local });
        if hover.map(|h| h.id) == self.hover.map(|h| h.id) {
            return;
        }
        self.hover = hover;
        if let Some(id) = hit {
            self.preview_loot(id, cx);
        }
        cx.notify();
    }

    fn preview_loot(&mut self, id: u32, cx: &mut Context<'_, Self>) {
        if self.loot.cache.contains_key(&id) {
            return;
        }
        let container = self
            .layout
            .as_ref()
            .and_then(|layout| layout.insight.containers().find(|c| c.id == id).cloned());
        let (Some(container), Some((root, world))) = (container, self.source.clone()) else {
            return;
        };
        let request = Request {
            root,
            world,
            marker: self.marker,
            wanted: vec![container],
            cached: vec![(id, None)],
        };
        let job = cx.background_spawn(fetch(request));
        cx.spawn(async move |view, cx| {
            let results = job.await;
            let update = view.update(cx, |panel, cx| panel.hover_loaded(results, cx));
            update.unwrap_or_else(|error| tracing::debug!(%error, "Structure inspector closed"));
        })
        .detach();
    }

    fn hover_loaded(
        &mut self,
        results: Result<
            Vec<(
                u32,
                axlauncher_core::desktop::seed_map::structure::loot::Loot,
            )>,
            String,
        >,
        cx: &mut Context<'_, Self>,
    ) {
        match results {
            Ok(results) => self.remember(&results),
            Err(error) => tracing::debug!(%error, "Could not preview chest loot"),
        }
        cx.notify();
    }

    /// The loot card and its anchor dot, placed inside the preview.
    pub(in crate::panel::lab::details) fn hover_card(
        &self,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        let hover = self.hover?;
        let loot = self
            .loot
            .cache
            .get(&hover.id)
            .filter(|loot| loot.supported && !loot.items.is_empty())?;
        let fill = SurfaceLevels::current(cx).card;
        let items = self.items(cx);
        let slots = loot.items.iter().take(SHOWN_ITEMS).enumerate();
        let slots = slots.map(|(index, item)| slot(index, item.count, items.icon(&item.id), fill));
        let grid = div()
            .grid()
            .grid_cols(SLOTS_PER_ROW as u16)
            .gap(px(2.))
            .children(slots.collect::<Vec<_>>());
        let card = self.card_frame(hover, grid.into_any_element(), loot, cx);
        let dot = div()
            .absolute()
            .left(hover.at.x - px(3.))
            .top(hover.at.y - px(3.))
            .size(px(6.))
            .rounded_full()
            .bg(rgb(ANCHOR));
        Some(
            div()
                .absolute()
                .inset_0()
                .child(dot)
                .child(card)
                .into_any_element(),
        )
    }

    fn card_frame(
        &self,
        hover: Hover,
        grid: AnyElement,
        loot: &Loot,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let muted = cx.theme().muted_foreground;
        let more = loot.items.len().saturating_sub(SHOWN_ITEMS);
        let bounds = self.preview.get();
        let left = (f32::from(hover.at.x) + CARD_OFFSET)
            .min(f32::from(bounds.size.width) - CARD_WIDTH - 8.)
            .max(8.);
        let top = (f32::from(hover.at.y) + CARD_OFFSET).max(8.);
        let more_text = tr(cx, "seed-map.preview.more-loot").replace("{count}", &more.to_string());
        let heading = h_flex()
            .justify_between()
            .child(
                Label::new(tr(cx, "seed-map.preview.chest-loot"))
                    .font_weight(axlauncher_ui::FontWeight::BOLD),
            )
            .child(Label::new(loot.items.len().to_string()).text_color(muted));
        v_flex()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(CARD_WIDTH))
            .gap_1()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(surfaces.border)
            .bg(surfaces.raised)
            .shadow(surfaces.float_shadow(cx))
            .text_xs()
            .child(heading)
            .child(grid)
            .when(more > 0, |card| {
                card.child(Label::new(more_text).text_color(muted))
            })
            .when(loot.estimated, |card| {
                card.child(Label::new(tr(cx, "seed-map.preview.estimated-loot")).text_color(muted))
            })
            .into_any_element()
    }
}

fn slot(index: usize, count: u32, icon: Option<Arc<RenderImage>>, fill: Hsla) -> AnyElement {
    let icon = icon.map(|icon| img(icon).size(px(SLOT_ICON)));
    let count = div()
        .absolute()
        .bottom_0()
        .right(px(1.))
        .text_size(px(COUNT_TEXT))
        .text_color(axlauncher_ui::white())
        .child(count.to_string());
    div()
        .id(("chest-slot", index))
        .relative()
        .size(px(SLOT))
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .bg(fill)
        .children(icon)
        .child(count)
        .into_any_element()
}
