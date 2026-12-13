// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Mineral candidate counts over an area and height range, in cancellable batches.

use super::{AreaPanel, Status};
use axlauncher_core::desktop::{
    data::DataRoot,
    seed_map::{
        InvalidSlice, Renderer, World,
        discovery::{Rect, contains},
        ores::OreKind,
    },
};
use axlauncher_ui::{AppContext, AsyncApp, Context, WeakEntity};
use std::collections::{BTreeMap, HashSet};

/// Ores generate across chunk borders, so each tile also scans one chunk around it.
const TILE_CHUNKS: i32 = 8;
const CHUNK_LIMIT: i32 = 1_875_000;
/// Chunks scanned per worker request; smaller batches make cancel react sooner.
const BATCH: usize = 25;
/// The original stopped counting at a million candidates.
const MAX_CANDIDATES: usize = 1_000_000;

/// Counted candidates per mineral; veins count with their ore.
pub(in crate::panel::lab) struct Tally {
    pub range: [i32; 2],
    found: BTreeMap<OreKind, HashSet<[i32; 3]>>,
    pub truncated: bool,
}

impl Tally {
    /// Minerals with candidates, most numerous first.
    pub fn counts(&self) -> Vec<(OreKind, usize)> {
        let mut counts = self
            .found
            .iter()
            .map(|(kind, found)| (*kind, found.len()))
            .filter(|(_, count)| *count > 0)
            .collect::<Vec<_>>();
        counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        counts
    }

    fn total(&self) -> usize {
        self.found.values().map(HashSet::len).sum()
    }
}

/// Veins are reported together with their ore, as in the original table.
fn group(kind: OreKind) -> OreKind {
    match kind {
        OreKind::IronVein => OreKind::Iron,
        OreKind::CopperVein => OreKind::Copper,
        other => other,
    }
}

/// One worker request: some chunks of a tile, for one ore.
struct Unit {
    area: Rect,
    chunks: Vec<[i32; 2]>,
    ore: OreKind,
}

fn tile_chunks(start: [i32; 2], end: [i32; 2]) -> Vec<[i32; 2]> {
    let clamp = |v: i32| v.clamp(-CHUNK_LIMIT, CHUNK_LIMIT);
    let xs = clamp(start[0] - 1)..=clamp(end[0] + 1);
    let zs = clamp(start[1] - 1)..=clamp(end[1] + 1);
    xs.flat_map(|x| zs.clone().map(move |z| [x, z])).collect()
}

fn tile(rect: Rect, [cx, cz]: [i32; 2]) -> (Rect, Vec<[i32; 2]>) {
    let [min, max] = rect;
    let end = [
        (cx + TILE_CHUNKS - 1).min(max[0].div_euclid(16)),
        (cz + TILE_CHUNKS - 1).min(max[1].div_euclid(16)),
    ];
    let area = [
        [min[0].max(cx * 16), min[1].max(cz * 16)],
        [max[0].min(end[0] * 16 + 15), max[1].min(end[1] * 16 + 15)],
    ];
    (area, tile_chunks([cx, cz], end))
}

fn units(rect: Rect, ores: &[OreKind]) -> Vec<Unit> {
    let [min, max] = rect;
    let starts = |low: i32, high: i32| {
        (low.div_euclid(16)..=high.div_euclid(16)).step_by(TILE_CHUNKS as usize)
    };
    let tiles = starts(min[0], max[0])
        .flat_map(|x| starts(min[1], max[1]).map(move |z| tile(rect, [x, z])))
        .collect::<Vec<_>>();
    let mut units = Vec::new();
    for (area, chunks) in tiles {
        let batches = chunks
            .chunks(BATCH)
            .map(<[[i32; 2]]>::to_vec)
            .collect::<Vec<_>>();
        units.extend(ores.iter().flat_map(|&ore| {
            batches.iter().map(move |batch| Unit {
                area,
                chunks: batch.clone(),
                ore,
            })
        }));
    }
    units
}

struct Run {
    root: DataRoot,
    world: World,
    range: [i32; 2],
    generation: u64,
    units: Vec<Unit>,
}

type Scanned = Result<(Vec<[i32; 3]>, bool), InvalidSlice>;

async fn scan(root: DataRoot, world: World, unit: Unit, [low, high]: [i32; 2]) -> Scanned {
    let renderer = Renderer::acquire(0)?;
    let mut hits = Vec::new();
    let mut truncated = false;
    for chunk in &unit.chunks {
        let cell = renderer.ores(&root, world, *chunk, &[unit.ore]).await?;
        truncated |= cell.truncated;
        let inside = cell.hits.into_iter().filter(|hit| {
            hit.kind == unit.ore
                && (low..=high).contains(&hit.at[1])
                && contains(unit.area, [hit.at[0], hit.at[2]])
        });
        hits.extend(inside.map(|hit| hit.at));
    }
    Ok((hits, truncated))
}

impl AreaPanel {
    async fn run_minerals(run: Run, view: WeakEntity<AreaPanel>, cx: &mut AsyncApp) {
        let Run {
            root,
            world,
            range,
            generation,
            units,
        } = run;
        let mut units = units.into_iter();
        let mut active = true;
        let id = generation;
        while active && let Some(unit) = units.next() {
            let (ore, chunks) = (unit.ore, unit.chunks.len());
            let scanned = cx
                .background_spawn(scan(root.clone(), world, unit, range))
                .await;
            let keep = view.update(cx, |panel, cx| panel.counted(id, ore, chunks, scanned, cx));
            active = keep.unwrap_or(false);
        }
        if !active {
            return;
        }
        let finish = view.update(cx, |panel, cx| panel.finish(generation, cx));
        finish.unwrap_or_else(|error| tracing::debug!(%error, "Area analysis closed"));
    }

    pub(super) fn count_minerals(&mut self, cx: &mut Context<'_, Self>) {
        let Some(range) = self.range(cx) else {
            return;
        };
        if self.scope.minerals.is_empty() {
            return;
        }
        let units = units(self.rect, &self.scope.minerals);
        let total = units.iter().map(|unit| unit.chunks.len()).sum();
        let generation = self.begin(total, false);
        self.ores = Some(Tally {
            range,
            found: BTreeMap::new(),
            truncated: false,
        });
        let job = Run {
            root: self.scope.root.clone(),
            world: self.scope.world,
            range,
            generation,
            units,
        };
        cx.spawn(async move |view, cx| Self::run_minerals(job, view, cx).await)
            .detach();
        cx.notify();
    }

    /// Whether the run continues after this batch of candidates is counted.
    fn counted(
        &mut self,
        generation: u64,
        ore: OreKind,
        chunks: usize,
        scanned: Scanned,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        cx.notify();
        let (Ok((hits, truncated)), Some(tally)) = (scanned, self.ores.as_mut()) else {
            self.status = Status::Failed;
            return false;
        };
        tally.truncated |= truncated;
        tally.found.entry(group(ore)).or_default().extend(hits);
        self.progress.done += chunks as f64;
        if tally.total() < MAX_CANDIDATES {
            return true;
        }
        tally.truncated = true;
        self.status = Status::Complete;
        false
    }

    pub(super) fn finish(&mut self, generation: u64, cx: &mut Context<'_, Self>) {
        if generation == self.generation && self.status == Status::Running {
            self.status = Status::Complete;
            cx.notify();
        }
    }
}

#[cfg(test)]
#[path = "../../../../../../tests/frontend/app/src/panel/lab/analysis/minerals.rs"]
mod tests;
