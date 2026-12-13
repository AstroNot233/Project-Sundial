// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Container loot search: find structures near the area, then match their predicted items.

use super::{AreaPanel, Status};
use crate::i18n::language;
use crate::panel::lab::items::Items;
use axlauncher_core::desktop::{
    data::DataRoot,
    seed_map::{
        Marker, Renderer, World,
        discovery::{Rect, contains, discovery_regions},
        structure::{
            Container, Insight,
            loot::{Loot, LootItem, merge},
        },
    },
};
use axlauncher_ui::{AppContext, AsyncApp, Context, WeakEntity};
use std::{collections::BTreeSet, sync::Arc};

/// Structures starting this far outside the area can still place chests inside it.
const MARGIN: i32 = 512;
const WORLD_EDGE: i32 = 30_000_000;
const MAX_STRUCTURES: usize = 50_000;
const MAX_CONTAINERS: usize = 100_000;
const MAX_MATCHES: usize = 2000;

/// One container with matching items.
pub(in crate::panel::lab) struct Match {
    pub marker: Marker,
    pub container: Container,
    pub items: Vec<LootItem>,
    pub estimated: bool,
    pub position_estimated: bool,
}

/// What the search found so far.
#[derive(Default)]
pub(in crate::panel::lab) struct Tally {
    pub query: String,
    pub matches: Vec<Match>,
    pub containers: usize,
    pub unsupported: usize,
    pub failed: usize,
    pub truncated: bool,
    pub unresolved: bool,
    attempted: usize,
}

/// One structure's facts and the loot of its containers inside the area.
struct Read {
    insight: Insight,
    loot: Vec<(Container, Result<Loot, String>)>,
}

#[derive(Clone)]
struct Source {
    root: DataRoot,
    world: World,
    rect: Rect,
}

fn padded([min, max]: Rect) -> Rect {
    let pad = |v: i32, d: i32| (v + d).clamp(-WORLD_EDGE, WORLD_EDGE);
    [
        [pad(min[0], -MARGIN), pad(min[1], -MARGIN)],
        [pad(max[0], MARGIN), pad(max[1], MARGIN)],
    ]
}

async fn read(source: Source, marker: Marker, budget: usize) -> Result<Read, String> {
    let renderer = Renderer::acquire(0).map_err(|error| format!("{error:?}"))?;
    let insight = renderer.insight(&source.root, source.world, marker).await?;
    let inside = insight
        .containers()
        .filter(|chest| contains(source.rect, [chest.x, chest.z]))
        .take(budget)
        .cloned()
        .collect::<Vec<_>>();
    let mut loot = Vec::with_capacity(inside.len());
    for chest in inside {
        let result = renderer
            .loot(&source.root, source.world, marker, &chest)
            .await;
        loot.push((chest, result));
    }
    Ok(Read { insight, loot })
}

async fn region_markers(
    source: Source,
    kinds: Vec<axlauncher_core::desktop::seed_map::Feature>,
    region: axlauncher_core::desktop::seed_map::Region,
    bounds: Rect,
) -> Result<Vec<Marker>, axlauncher_core::desktop::seed_map::InvalidSlice> {
    Renderer::acquire(0)?
        .structures_in(&source.root, source.world, region, bounds, &kinds)
        .await
}

impl AreaPanel {
    async fn discover(
        source: &Source,
        kinds: &[axlauncher_core::desktop::seed_map::Feature],
        view: &WeakEntity<AreaPanel>,
        generation: u64,
        cx: &mut AsyncApp,
    ) -> Option<Vec<Marker>> {
        let bounds = padded(source.rect);
        let mut found = BTreeSet::new();
        let mut regions = discovery_regions(bounds).into_iter();
        while found.len() < MAX_STRUCTURES
            && let Some(region) = regions.next()
        {
            let job = region_markers(source.clone(), kinds.to_vec(), region, bounds);
            let markers = cx.background_spawn(job).await;
            let keep = view.update(cx, |panel, cx| panel.discovered(generation, &markers, cx));
            keep.ok().filter(|active| *active)?;
            found.extend(markers.ok()?);
        }
        Some(found.into_iter().take(MAX_STRUCTURES).collect())
    }

    async fn run_search(
        source: Source,
        kinds: Vec<axlauncher_core::desktop::seed_map::Feature>,
        generation: u64,
        view: WeakEntity<AreaPanel>,
        cx: &mut AsyncApp,
    ) {
        let Some(markers) = Self::discover(&source, &kinds, &view, generation, cx).await else {
            return;
        };
        let total = markers.len();
        let started = view.update(cx, |panel, cx| panel.analyzing(generation, total, cx));
        if !started.unwrap_or(false) {
            return;
        }
        let mut markers = markers.into_iter();
        let mut active = true;
        let id = generation;
        while active && let Some(marker) = markers.next() {
            let budget = view
                .update(cx, |panel, _| panel.container_budget())
                .unwrap_or(0);
            let result = cx
                .background_spawn(read(source.clone(), marker, budget))
                .await;
            let keep = view.update(cx, |panel, cx| panel.searched(id, marker, result, cx));
            active = keep.unwrap_or(false);
        }
        if !active {
            return;
        }
        let finish = view.update(cx, |panel, cx| panel.finish(generation, cx));
        finish.unwrap_or_else(|error| tracing::debug!(%error, "Area analysis closed"));
    }
}

/// Items whose id or translated name contains the lowercase query.
fn matching(
    items: &[LootItem],
    query: &str,
    catalog: &Items,
    cx: &axlauncher_ui::App,
) -> Vec<LootItem> {
    let language = language(cx);
    let found = items.iter().filter(|item| {
        item.id.to_lowercase().contains(query)
            || catalog
                .name(&item.id, language)
                .to_lowercase()
                .contains(query)
    });
    merge(found.cloned().collect())
}

impl AreaPanel {
    pub(super) fn search_loot(&mut self, cx: &mut Context<'_, Self>) {
        let query = self.query.read(cx).value().trim().to_owned();
        if query.is_empty() {
            return;
        }
        let generation = self.begin(0, true);
        self.loot = Some(Tally {
            query,
            ..Tally::default()
        });
        if self.scope.structures.is_empty() {
            self.status = Status::Complete;
            cx.notify();
            return;
        }
        self.progress.total = discovery_regions(padded(self.rect)).len();
        let source = Source {
            root: self.scope.root.clone(),
            world: self.scope.world,
            rect: self.rect,
        };
        let kinds = self.scope.structures.clone();
        cx.spawn(async move |view, cx| Self::run_search(source, kinds, generation, view, cx).await)
            .detach();
        cx.notify();
    }

    fn discovered(
        &mut self,
        generation: u64,
        markers: &Result<Vec<Marker>, axlauncher_core::desktop::seed_map::InvalidSlice>,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        cx.notify();
        if markers.is_err() {
            self.status = Status::Failed;
            return false;
        }
        self.progress.done += 1.;
        true
    }

    fn analyzing(&mut self, generation: u64, total: usize, cx: &mut Context<'_, Self>) -> bool {
        if generation != self.generation {
            return false;
        }
        if let Some(tally) = self.loot.as_mut() {
            tally.truncated |= total >= MAX_STRUCTURES;
        }
        self.progress = super::Progress {
            done: 0.,
            total,
            discovering: false,
        };
        cx.notify();
        true
    }

    fn container_budget(&self) -> usize {
        self.loot
            .as_ref()
            .map_or(0, |tally| MAX_CONTAINERS.saturating_sub(tally.attempted))
    }

    fn searched(
        &mut self,
        generation: u64,
        marker: Marker,
        result: Result<Read, String>,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        cx.notify();
        self.progress.done += 1.;
        let catalog = self.catalog(cx);
        let Some(tally) = self.loot.as_mut() else {
            return false;
        };
        match result {
            Ok(read) => tally.add(marker, read, &catalog, cx),
            Err(error) => {
                tracing::debug!(%error, "Could not read structure loot");
                tally.failed += 1;
            }
        }
        let room = tally.attempted < MAX_CONTAINERS && tally.matches.len() < MAX_MATCHES;
        tally.truncated |= !room;
        if !room {
            self.status = Status::Complete;
        }
        room
    }

    pub(super) fn catalog(&self, cx: &axlauncher_ui::App) -> Arc<Items> {
        self.items.read(cx).clone()
    }
}

impl Tally {
    fn add(&mut self, marker: Marker, read: Read, catalog: &Items, cx: &axlauncher_ui::App) {
        let insight = read.insight;
        self.truncated |= insight.truncated || insight.has_limit("partial_layout");
        if !insight.supported {
            self.unsupported += 1;
        }
        let position_estimated = insight.has_limit("container_positions_approximate");
        let query = self.query.to_lowercase();
        for (container, loot) in read.loot {
            let found = Found {
                marker,
                container,
                position_estimated,
            };
            self.add_container(found, loot, &query, catalog, cx);
        }
    }

    fn add_container(
        &mut self,
        found: Found,
        loot: Result<Loot, String>,
        query: &str,
        catalog: &Items,
        cx: &axlauncher_ui::App,
    ) {
        self.attempted += 1;
        let Ok(loot) = loot else {
            self.failed += 1;
            return;
        };
        self.containers += 1;
        self.truncated |= loot.truncated;
        self.unresolved |= !loot.unresolved_tables.is_empty();
        if !loot.supported {
            self.unsupported += 1;
            return;
        }
        let items = matching(&loot.items, query, catalog, cx);
        if items.is_empty() || self.matches.len() >= MAX_MATCHES {
            return;
        }
        self.matches.push(Match {
            marker: found.marker,
            estimated: loot.estimated || found.container.estimated,
            container: found.container,
            items,
            position_estimated: found.position_estimated,
        });
    }
}

/// A container being added, with where it came from.
struct Found {
    marker: Marker,
    container: Container,
    position_estimated: bool,
}
