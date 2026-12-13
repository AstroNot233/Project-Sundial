// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Center-first ore scans of the viewport in cancellable batches, as the original ore layer.

use super::ores::{Hit, ORE_MAX_SCALE, ORES, scan_budget};
use crate::lab::{Lab, Mode};
use axlauncher_core::desktop::data::DataRoot;
use axlauncher_core::desktop::seed_map::{
    InvalidSlice, LANES, Renderer, World,
    ores::{ORE_MIN_VERSION, OreChunk, OreKind, supports_ores},
};
use axlauncher_ui::{AppContext, AsyncApp, Context, Task, WeakEntity};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    time::Duration,
};

const CACHE_LIMIT: usize = 6_000;
const CACHE_TARGET: usize = 5_400;
const SCAN_BATCH: usize = 8;
/// Panning restarts the scan; it waits this long for the view to settle.
const SCAN_DELAY: Duration = Duration::from_millis(180);
/// Ore scans share the last tile lane so tiles keep two lanes to themselves.
const ORE_LANE: usize = LANES - 1;

type Scanned = Result<Vec<([i32; 2], OreChunk)>, InvalidSlice>;

async fn scan_batch(
    root: DataRoot,
    world: World,
    kinds: Vec<OreKind>,
    batch: Vec<[i32; 2]>,
) -> Scanned {
    let renderer = Renderer::acquire(ORE_LANE)?;
    let mut cells = Vec::with_capacity(batch.len());
    for chunk in batch {
        cells.push((chunk, renderer.ores(&root, world, chunk, &kinds).await?));
    }
    Ok(cells)
}

/// One pass over the uncached chunks of the view.
struct Scan {
    root: DataRoot,
    world: World,
    kinds: Vec<OreKind>,
    missing: Vec<[i32; 2]>,
    generation: u64,
}

impl Lab {
    async fn run_scan(scan: Scan, view: WeakEntity<Lab>, cx: &mut AsyncApp) {
        cx.background_executor().timer(SCAN_DELAY).await;
        let mut batches = scan.missing.chunks(SCAN_BATCH);
        let mut active = view
            .read_with(cx, |lab, _| lab.ores.is_current(scan.generation))
            .unwrap_or(false);
        while active && let Some(batch) = batches.next() {
            let job = scan_batch(
                scan.root.clone(),
                scan.world,
                scan.kinds.clone(),
                batch.to_vec(),
            );
            let scanned = cx.background_spawn(job).await;
            let generation = scan.generation;
            let keep = view.update(cx, |lab, cx| lab.ores_scanned(generation, scanned, cx));
            active = keep.unwrap_or(false);
        }
    }
}

/// Chunks touching the view, optionally sorted nearest the center first.
fn viewport_chunks(camera: super::Camera, sorted: bool) -> Vec<[i32; 2]> {
    let [left, top] = camera.world(camera.bounds.origin);
    let [right, bottom] = camera.world(camera.bounds.bottom_right());
    let chunk = |v: f64| (v.floor() as i32).div_euclid(16);
    let (xs, zs) = (chunk(left)..=chunk(right), chunk(top)..=chunk(bottom));
    let mut chunks = xs
        .flat_map(|x| zs.clone().map(move |z| [x, z]))
        .collect::<Vec<_>>();
    if sorted {
        let [cx, cz] = camera.center.map(|v| v / 16.);
        let distance = |[x, z]: [i32; 2]| (f64::from(x) - cx).powi(2) + (f64::from(z) - cz).powi(2);
        chunks.sort_by(|a, b| distance(*a).total_cmp(&distance(*b)));
    }
    chunks
}

/// What a scan context depends on; a change discards the chunk cache.
#[derive(Clone, PartialEq, Eq)]
struct ScanKey {
    world: axlauncher_core::desktop::seed_map::World,
    kinds: BTreeSet<OreKind>,
}

/// Chunk cache and scan progress for the active viewport.
#[derive(Default)]
pub(super) struct OreScan {
    cache: HashMap<[i32; 2], Vec<Hit>>,
    key: Option<ScanKey>,
    generation: u64,
    scanning: bool,
    truncated: bool,
    processed: usize,
    total: usize,
    failed: bool,
    hits: Vec<Hit>,
    task: Option<Task<()>>,
}

impl OreScan {
    fn is_current(&self, generation: u64) -> bool {
        self.generation == generation
    }

    fn track(&mut self, task: Task<()>) {
        self.stop_task();
        self.task = Some(task);
    }

    fn stop_task(&mut self) {
        drop(self.task.take());
    }

    pub fn stop(&mut self) {
        self.stop_task();
        self.generation += 1;
        self.scanning = false;
    }

    fn prune(&mut self, center: [i32; 2]) {
        if self.cache.len() <= CACHE_LIMIT {
            return;
        }
        let distance = |[cx, cz]: [i32; 2]| {
            let (dx, dz) = (i64::from(cx - center[0]), i64::from(cz - center[1]));
            dx * dx + dz * dz
        };
        let mut chunks = self.cache.keys().copied().collect::<Vec<_>>();
        chunks.sort_by_key(|&chunk| std::cmp::Reverse(distance(chunk)));
        let excess = self.cache.len() - CACHE_TARGET;
        for chunk in chunks.into_iter().take(excess) {
            self.cache.remove(&chunk);
        }
    }
}

impl OreScan {
    pub fn hits(&self) -> impl Iterator<Item = &Hit> {
        self.hits.iter()
    }

    pub fn progress(&self) -> Option<(usize, usize)> {
        self.scanning.then_some((self.processed, self.total))
    }

    pub fn failed(&self) -> bool {
        self.failed
    }

    pub fn truncated(&self) -> bool {
        self.truncated
    }

    fn missing(&mut self, camera: super::Camera, kinds: &BTreeSet<OreKind>) -> Vec<[i32; 2]> {
        let budget = scan_budget(kinds);
        let missing = viewport_chunks(camera, true)
            .into_iter()
            .filter(|chunk| !self.cache.contains_key(chunk))
            .take(budget)
            .collect::<Vec<_>>();
        self.stop();
        self.processed = 0;
        self.total = missing.len();
        self.scanning = !missing.is_empty();
        if self.scanning {
            self.failed = false;
        }
        missing
    }

    fn receive(&mut self, scanned: Scanned, center: [i32; 2]) -> bool {
        let cells = match scanned {
            Ok(cells) => cells,
            Err(error) => {
                tracing::warn!(?error, "Ore scan failed");
                self.failed = true;
                self.scanning = false;
                return false;
            }
        };
        self.failed = false;
        self.processed += cells.len();
        self.store(cells);
        self.prune(center);
        self.scanning = self.processed < self.total;
        true
    }

    fn clear_view(&mut self) {
        self.stop();
        self.hits.clear();
        self.processed = 0;
        self.total = 0;
    }

    fn adopt(&mut self, world: World, kinds: &BTreeSet<OreKind>) {
        let same = self
            .key
            .as_ref()
            .is_some_and(|key| key.world.same_ores(world) && key.kinds == *kinds);
        if same {
            return;
        }
        self.key = Some(ScanKey {
            world,
            kinds: kinds.clone(),
        });
        self.cache.clear();
        self.truncated = false;
        self.failed = false;
    }

    /// Keeps one candidate per ore and column, nearest the view center first.
    fn rebuild(
        &mut self,
        chunks: &[[i32; 2]],
        kinds: &BTreeSet<OreKind>,
        [low, high]: [i32; 2],
        center: [f64; 2],
    ) {
        let mut columns = HashSet::new();
        let mut hits = chunks
            .iter()
            .filter_map(|chunk| self.cache.get(chunk))
            .flatten()
            .filter(|hit| kinds.contains(&hit.kind) && (low..=high).contains(&hit.at[1]))
            .filter(|hit| columns.insert((hit.kind, hit.at[0], hit.at[2])))
            .copied()
            .collect::<Vec<Hit>>();
        let distance = |hit: &Hit| {
            (f64::from(hit.at[0]) - center[0]).powi(2) + (f64::from(hit.at[2]) - center[1]).powi(2)
        };
        hits.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
        self.hits = hits;
    }

    fn store(&mut self, cells: Vec<([i32; 2], OreChunk)>) {
        for (chunk, cell) in cells {
            self.truncated |= cell.truncated;
            let hits = cell.hits.into_iter().map(|hit| Hit {
                kind: hit.kind,
                at: hit.at,
            });
            self.cache.insert(chunk, hits.collect());
        }
    }
}

impl Lab {
    /// Ores the selected release generates in the current dimension, in table order.
    pub(in crate::lab) fn available_ores(&self, cx: &axlauncher_ui::App) -> Vec<OreKind> {
        if !self.ores_supported() {
            return Vec::new();
        }
        ORES.iter()
            .filter(|ore| ore.dimension == self.dimension)
            .map(|ore| ore.kind)
            .filter(|&kind| self.ore_supported(kind, cx))
            .collect()
    }

    /// Ore prediction needs Java 1.13; the End has no ores to scan.
    pub(in crate::lab) fn ores_supported(&self) -> bool {
        self.world
            .is_some_and(|world| world.version_code() >= ORE_MIN_VERSION)
    }

    fn scan_target(&self, cx: &axlauncher_ui::App) -> Option<(World, BTreeSet<OreKind>)> {
        let world = self
            .world
            .filter(|_| self.mode == Mode::Ores && self.error.is_none())?;
        let kinds = self.filter.active(&self.available_ores(cx));
        let ready = supports_ores(world) && self.camera.scale <= ORE_MAX_SCALE && !kinds.is_empty();
        ready.then_some((world, kinds))
    }

    /// Rebuilds visible candidates and schedules a scan of uncached chunks.
    pub(in crate::lab) fn refresh_ores(&mut self, cx: &mut Context<'_, Self>) {
        let Some((world, kinds)) = self.scan_target(cx) else {
            self.ores.clear_view();
            return;
        };
        self.ores.adopt(world, &kinds);
        self.rebuild_ores(cx);
        let missing = self.ores.missing(self.camera, &kinds);
        if missing.is_empty() {
            return;
        }
        self.start_scan(world, kinds.into_iter().collect(), missing, cx);
    }

    /// Reapplies the kind and Y filters without scanning.
    pub(in crate::lab) fn rebuild_ores(&mut self, cx: &axlauncher_ui::App) {
        let available = self.available_ores(cx);
        let kinds = self.filter.active(&available);
        let bounds = self.filter.y_bounds(&available);
        let chunks = viewport_chunks(self.camera, false);
        let center = self.camera.center;
        self.ores.rebuild(&chunks, &kinds, bounds, center);
    }

    fn start_scan(
        &mut self,
        world: World,
        kinds: Vec<OreKind>,
        missing: Vec<[i32; 2]>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let generation = self.ores.generation;
        let scan = Scan {
            root,
            world,
            kinds,
            missing,
            generation,
        };
        self.ores
            .track(cx.spawn(async move |view, cx| Self::run_scan(scan, view, cx).await));
    }

    fn ores_scanned(
        &mut self,
        generation: u64,
        scanned: Scanned,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if !self.ores.is_current(generation) {
            return false;
        }
        cx.notify();
        let center = self.camera.center.map(|v| (v / 16.).floor() as i32);
        if !self.ores.receive(scanned, center) {
            return false;
        }
        self.rebuild_ores(cx);
        self.ores.scanning
    }
}

#[cfg(test)]
#[path = "../../../../../tests/frontend/lab/src/lab/ores/scan.rs"]
mod tests;
