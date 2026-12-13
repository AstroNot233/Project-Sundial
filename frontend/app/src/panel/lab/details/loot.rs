// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The loot tab: one container or all of them, with item art, enchantments and copying.

use super::{Inspector, Tab, labels};
use crate::i18n::tr;
use crate::panel::lab::items::Items;
use axlauncher_core::desktop::data::DataRoot;
use axlauncher_core::desktop::seed_map::structure::{
    Container,
    loot::{Loot, LootItem},
};
use axlauncher_core::desktop::seed_map::{Marker, Renderer, World};
use axlauncher_ui::{
    App, AppContext, ClipboardItem, Context, Entity, IndexPath, SelectEvent, SelectState, Window,
};
use std::{collections::HashMap, sync::Arc};

mod hover;
mod view;

pub(super) use hover::Hover;

/// Cached containers per structure, like the original's 32-entry cache.
const CACHE_LIMIT: usize = 32;

/// The loot tab's container choice, cache and shown result.
#[derive(Default)]
pub(super) struct LootPanel {
    select: Option<Entity<SelectState<Vec<String>>>>,
    cache: HashMap<u32, Loot>,
    shown: Option<Shown>,
    pub busy: bool,
    failed: bool,
    copied: bool,
    generation: u64,
}

/// The displayed result; with all containers, each item remembers its source.
#[derive(Clone)]
struct Shown {
    loot: Loot,
    items: Vec<(LootItem, Option<u32>)>,
}

/// Drops one cached container when a new one would exceed the cache limit.
fn make_room(cache: &mut HashMap<u32, Loot>, incoming: u32) {
    if cache.len() < CACHE_LIMIT || cache.contains_key(&incoming) {
        return;
    }
    if let Some(key) = cache.keys().next().copied() {
        cache.remove(&key);
    }
}

/// The containers to fetch, with any loot already cached for them.
struct Request {
    root: DataRoot,
    world: World,
    marker: Marker,
    wanted: Vec<Container>,
    cached: Vec<(u32, Option<Loot>)>,
}

struct Reply {
    generation: u64,
    all: bool,
    results: Result<Vec<(u32, Loot)>, String>,
}

async fn fetch(request: Request) -> Result<Vec<(u32, Loot)>, String> {
    let renderer = Renderer::acquire(0).map_err(|error| format!("{error:?}"))?;
    let mut results = Vec::new();
    for (container, (id, cached)) in request.wanted.iter().zip(request.cached) {
        let loot = match cached {
            Some(loot) => loot,
            None => {
                let (root, world, marker) = (&request.root, request.world, request.marker);
                renderer.loot(root, world, marker, container).await?
            }
        };
        results.push((id, loot));
    }
    Ok(results)
}

fn select_row(
    select: &Entity<SelectState<Vec<String>>>,
    row: usize,
    window: &mut Window,
    cx: &mut App,
) {
    let index = Some(IndexPath::default().row(row));
    select.update(cx, |select, cx| {
        select.set_selected_index(index, window, cx)
    });
}

fn combine(results: &[(u32, Loot)]) -> Shown {
    let mut loot = Loot::default();
    let mut items = Vec::new();
    for (id, result) in results {
        loot.supported |= result.supported;
        loot.truncated |= result.truncated;
        loot.estimated |= result.estimated;
        loot.items.extend(result.items.iter().cloned());
        loot.unresolved_tables
            .extend(result.unresolved_tables.iter().cloned());
        items.extend(result.items.iter().cloned().map(|item| (item, Some(*id))));
    }
    loot.unresolved_tables.sort();
    loot.unresolved_tables.dedup();
    Shown { loot, items }
}

impl Inspector {
    fn containers(&self) -> impl Iterator<Item = &Container> {
        self.layout
            .iter()
            .flat_map(|layout| layout.insight.containers())
    }

    /// One label per container: table name, its number and position.
    pub(super) fn container_label(&self, container: &Container, cx: &App) -> String {
        let number = self
            .containers()
            .position(|known| known.id == container.id)
            .map_or(0, |index| index + 1);
        let table = container.table.as_deref().unwrap_or("chests/ancient_city");
        tr(cx, "seed-map.details.named-container")
            .replace("{name}", labels::table(table, cx))
            .replace("{number}", &number.to_string())
            .replace("{x}", &container.x.to_string())
            .replace("{z}", &container.z.to_string())
    }

    /// Builds the container picker once the details have arrived.
    pub(super) fn sync_loot_select(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.loot.select.is_some() || self.containers().next().is_none() {
            return;
        }
        let mut labels = vec![tr(cx, "seed-map.details.all-containers").to_owned()];
        labels.extend(
            self.containers()
                .map(|container| self.container_label(container, cx)),
        );
        let select = cx.new(|cx| SelectState::new(labels, Some(IndexPath::default()), window, cx));
        cx.subscribe(&select, |this, _, _: &SelectEvent<Vec<String>>, cx| {
            this.load_loot(cx)
        })
        .detach();
        self.loot.select = Some(select);
    }

    /// `None` selects every container.
    fn chosen_container(&self, cx: &App) -> Option<Container> {
        let row = self.loot.select.as_ref()?.read(cx).selected_index(cx)?.row;
        self.containers().nth(row.checked_sub(1)?).cloned()
    }

    pub(super) fn open_container(
        &mut self,
        id: u32,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.tab = Tab::Loot;
        self.sync_loot_select(window, cx);
        let row = self
            .containers()
            .position(|c| c.id == id)
            .map_or(0, |index| index + 1);
        if let Some(select) = self.loot.select.clone() {
            select_row(&select, row, window, cx);
        }
        self.load_loot(cx);
    }

    /// Fetches the chosen loot off the UI thread; a newer choice discards older replies.
    pub(super) fn load_loot(&mut self, cx: &mut Context<'_, Self>) {
        if self.tab != Tab::Loot || self.containers().next().is_none() || self.source.is_none() {
            return;
        }
        self.loot.generation += 1;
        self.loot.busy = true;
        self.loot.failed = false;
        self.loot.copied = false;
        self.loot.shown = None;
        let chosen = self.chosen_container(cx);
        let all = chosen.is_none();
        let wanted = chosen.map_or_else(
            || self.containers().cloned().collect(),
            |container| vec![container],
        );
        let cached = wanted
            .iter()
            .map(|container| (container.id, self.loot.cache.get(&container.id).cloned()))
            .collect::<Vec<_>>();
        let Some((root, world)) = self.source.clone() else {
            return;
        };
        let marker = self.marker;
        let generation = self.loot.generation;
        let request = Request {
            root,
            world,
            marker,
            wanted,
            cached,
        };
        let job = cx.background_spawn(fetch(request));
        cx.spawn(async move |view, cx| {
            let reply = Reply {
                generation,
                all,
                results: job.await,
            };
            view.update(cx, |panel, cx| panel.loot_loaded(reply, cx))
                .unwrap_or_else(|error| tracing::debug!(%error, "Structure inspector closed"));
        })
        .detach();
    }

    fn loot_loaded(&mut self, reply: Reply, cx: &mut Context<'_, Self>) {
        let Reply {
            generation,
            all,
            results,
        } = reply;
        if generation != self.loot.generation {
            return;
        }
        self.loot.busy = false;
        cx.notify();
        let results = match results {
            Ok(results) => results,
            Err(error) => {
                tracing::warn!(%error, "Could not predict container loot");
                self.loot.failed = true;
                return;
            }
        };
        self.remember(&results);
        self.loot.shown = Some(if all {
            combine(&results)
        } else {
            let loot = results
                .into_iter()
                .next()
                .map(|(_, loot)| loot)
                .unwrap_or_default();
            let items = loot
                .items
                .iter()
                .cloned()
                .map(|item| (item, None))
                .collect();
            Shown { loot, items }
        });
    }

    fn remember(&mut self, results: &[(u32, Loot)]) {
        for (id, loot) in results {
            make_room(&mut self.loot.cache, *id);
            self.loot.cache.insert(*id, loot.clone());
        }
    }

    fn copy_loot(&mut self, cx: &mut Context<'_, Self>) {
        let Some(shown) = &self.loot.shown else {
            return;
        };
        match serde_json::to_string_pretty(&shown.loot) {
            Ok(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.loot.copied = true;
            }
            Err(error) => {
                tracing::warn!(%error, "Could not serialize loot");
                self.loot.failed = true;
            }
        }
        cx.notify();
    }

    pub(super) fn items(&self, cx: &App) -> Arc<Items> {
        self.inputs.items.read(cx).clone()
    }
}
