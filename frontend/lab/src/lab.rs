// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The lab keeps its seed map alive across sidebar navigation.

mod analysis;
#[path = "lab/navigation/area.rs"]
mod area;
#[path = "lab/controls/biome_panel.rs"]
mod biome_panel;
mod biomes;
#[path = "lab/canvas/camera.rs"]
mod camera;
mod details;
mod features;
#[path = "lab/navigation/gestures.rs"]
mod gestures;
#[path = "lab/canvas/highlight.rs"]
mod highlight;
mod icons;
mod items;
#[path = "lab/navigation/journal.rs"]
mod journal;
#[path = "lab/controls/journal_view.rs"]
mod journal_view;
#[path = "lab/canvas/layouts.rs"]
mod layouts;
#[path = "lab/canvas/markers.rs"]
mod markers;
#[path = "lab/controls/mode.rs"]
mod mode;
#[path = "lab/ores/art.rs"]
mod ore_art;
#[path = "lab/ores/marks.rs"]
mod ore_marks;
#[path = "lab/ores/view.rs"]
mod ore_picker;
#[path = "lab/ores/scan.rs"]
mod ore_scan;
mod ores;
mod overlays;
#[path = "lab/canvas/paint.rs"]
mod paint;
#[path = "lab/controls/pickers.rs"]
mod pickers;
#[path = "lab/controls/popup.rs"]
mod popup;
#[path = "lab/navigation/profiles.rs"]
mod profiles;
#[path = "lab/canvas/rulers.rs"]
mod rulers;
#[path = "lab/canvas/sharp.rs"]
mod sharp;
#[path = "lab/controls/split.rs"]
mod split;
#[path = "lab/canvas/stage.rs"]
mod stage;
#[path = "lab/canvas/stream.rs"]
mod stream;
#[path = "lab/controls/strip.rs"]
mod strip;
#[path = "lab/canvas/tiles.rs"]
mod tiles;
#[path = "lab/controls/toolbar.rs"]
mod toolbar;
#[path = "lab/navigation/tools.rs"]
mod tools;
mod underground;
#[path = "lab/controls/view.rs"]
mod view;

use crate::picker::Picker;
use axlauncher_core::desktop::data::DataRoot;
use axlauncher_core::desktop::seed_history::{SeedEntry, SeedHistory, SeedSource};
use axlauncher_core::desktop::seed_map::{
    Dimension, Feature, InvalidSlice, LANES, Layers, Marker, World,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    App, Context, Entity, FocusHandle, InputState, Pixels, Point, SelectState, Window,
};
use camera::Camera;
use pickers::Edition;
use tiles::Tiles;

/// Map surface toggles that do not change the generated world.
#[derive(Default)]
struct Chrome {
    names: bool,
    layers_open: bool,
    settings_open: bool,
    grid: bool,
    chunk_grid: bool,
    expanded: bool,
    measuring: bool,
}

pub(super) struct Lab {
    root: Option<DataRoot>,
    layers: Layers,
    icons: icons::Icons,
    icons_loading: bool,
    chrome: Chrome,
    details: Option<Entity<details::Inspector>>,
    terrain: bool,
    contours: bool,
    seed: Entity<InputState>,
    coordinates: [Entity<InputState>; 2],
    version: Entity<SelectState<Vec<&'static str>>>,
    edition: Picker<Edition>,
    depth: Picker<i32>,
    dimension: Dimension,
    camera: Camera,
    world: Option<World>,
    tiles: Tiles,
    sharp: sharp::Sharp,
    layouts: layouts::MapLayouts,
    area: analysis::Area,
    split: split::Split,
    split_focus: FocusHandle,
    error: Option<InvalidSlice>,
    pointer: Option<Point<Pixels>>,
    drag: Option<gestures::Drag>,
    pin: Option<[i32; 2]>,
    pick: Pick,
    part_focus: Option<usize>,
    ruler: Vec<[i32; 2]>,
    zoom_target: Option<(Point<Pixels>, f64)>,
    highlight: biome_panel::Highlight,
    biome_search: Entity<InputState>,
    history: SeedHistory,
    history_io: journal::HistoryQueue,
    generated_seed: Option<SeedEntry>,
    seed_source: Option<SeedSource>,
    seed_label: Option<String>,
    notice: Option<String>,
    marker_name: Entity<InputState>,
    marker_color: u32,
    drafting: bool,
    spawn: Option<[i32; 2]>,
    linked: Option<tools::Linked>,
    profiles: profiles::Profiles,
    mode: Mode,
    underground: Option<underground::FlyView>,
    /// Keeps the seed map workers running while the lab is open; each request alone would
    /// otherwise start and stop a worker process.
    leases: Vec<axlauncher_core::desktop::seed_map::Renderer>,
    ores: ore_scan::OreScan,
    filter: ores::OreFilter,
    ore_sliders: Option<ore_picker::RangeSliders>,
    ore_art: ore_art::OreArt,
    items: Entity<std::sync::Arc<items::Items>>,
    items_loading: bool,
    focus: FocusHandle,
}

/// What the map draws over the biome tiles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Structures,
    Ores,
    Underground,
}

/// The kind of thing the pin points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    Point,
    Feature(Marker),
    Spawn,
    Custom(usize),
    Ore(ores::Hit),
}

impl Lab {
    fn select_dimension(
        &mut self,
        dimension: Dimension,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if dimension == self.dimension {
            return;
        }
        self.link_dimension(self.dimension, dimension);
        self.sync_center(window, cx);
        self.dimension = dimension;
        self.generate(cx);
    }

    fn refresh(&mut self, cx: &mut Context<'_, Self>) {
        cx.notify();
        let Some(world) = self.world else {
            return;
        };
        if self.root.is_none() || self.error.is_some() {
            return;
        }
        self.tiles.plan(world, self.camera);
        for lane in 0..LANES {
            self.start_lane(lane, cx);
        }
        self.request_sharp(cx);
        self.request_layouts(cx);
        self.refresh_ores(cx);
    }

    pub(super) fn new(window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let marker_name = cx.new(|cx| {
            InputState::new(window, cx).placeholder(crate::i18n::tr(cx, "seed-map.marker-name"))
        });
        Self {
            root: None,
            highlight: biome_panel::Highlight::default(),
            biome_search: Self::search_field(window, cx),
            history: SeedHistory::default(),
            history_io: journal::HistoryQueue::default(),
            generated_seed: None,
            seed_source: None,
            seed_label: None,
            notice: None,
            marker_name,
            marker_color: journal::MARKER_COLORS[0],
            drafting: false,
            layers: features::default_layers(),
            icons: icons::Icons::default(),
            icons_loading: false,
            chrome: Chrome::default(),
            details: None,
            terrain: true,
            contours: false,
            seed: Self::field("10292992", window, cx),
            coordinates: [Self::field("0", window, cx), Self::field("0", window, cx)],
            version: Self::version_picker(window, cx),
            edition: Self::edition_picker(window, cx),
            depth: Self::depth_picker(window, cx),
            dimension: Dimension::Overworld,
            camera: Camera::default(),
            world: None,
            tiles: Tiles::default(),
            sharp: sharp::Sharp::default(),
            layouts: layouts::MapLayouts::default(),
            area: analysis::Area::default(),
            split: split::Split::default(),
            split_focus: cx.focus_handle(),
            error: None,
            pointer: None,
            drag: None,
            pin: None,
            pick: Pick::Point,
            part_focus: None,
            ruler: Vec::new(),
            zoom_target: None,
            spawn: None,
            linked: None,
            profiles: profiles::Profiles::default(),
            mode: Mode::default(),
            underground: None,
            leases: Vec::new(),
            ores: ore_scan::OreScan::default(),
            filter: ores::OreFilter::with_default(),
            ore_sliders: None,
            ore_art: ore_art::OreArt::default(),
            items: cx.new(|_| std::sync::Arc::default()),
            items_loading: false,
            focus: cx.focus_handle(),
        }
    }

    pub(super) fn open(&mut self, root: Option<DataRoot>, cx: &mut Context<'_, Self>) {
        self.root = root;
        self.hold_workers();
        self.load_history(cx);
        self.load_icons(cx);
        self.load_items(cx);
        if self.world.is_none() || self.error.is_some() {
            self.generate(cx);
        } else {
            self.refresh(cx);
        }
    }

    pub(super) fn close(&mut self, cx: &mut Context<'_, Self>) {
        self.cancel_analysis(cx);
        self.root = None;
        self.underground = None;
        self.layouts = layouts::MapLayouts::default();
        self.leases.clear();
        self.tiles.stop();
        self.ores.stop();
        self.drag = None;
        self.pointer = None;
        self.zoom_target = None;
    }

    pub(super) fn refresh_language(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.refresh_configuration_labels(window, cx);
        cx.notify();
        let Some(inspector) = &self.details else {
            return;
        };
        inspector.update(cx, |inspector, cx| {
            inspector.refresh_loot_labels(window, cx)
        });
    }

    fn hold_workers(&mut self) {
        if !self.leases.is_empty() {
            return;
        }
        let acquired = (0..axlauncher_core::desktop::seed_map::LANES)
            .map(axlauncher_core::desktop::seed_map::Renderer::acquire);
        match acquired.collect::<Result<Vec<_>, _>>() {
            Ok(leases) => self.leases = leases,
            Err(error) => tracing::warn!(?error, "Could not hold the seed map workers"),
        }
    }

    fn generate(&mut self, cx: &mut Context<'_, Self>) {
        self.fit_dimension(cx);
        self.fit_mode(cx);
        let (world, center) = match self.request(cx) {
            Ok(request) => request,
            Err(error) => {
                self.error = Some(error);
                self.tiles.stop();
                cx.notify();
                return;
            }
        };
        if self.root.is_none() {
            self.error = Some(InvalidSlice::Engine("No launcher data directory".into()));
            cx.notify();
            return;
        }
        let previous = self.world;
        if previous.is_some_and(|old| !old.same_ores(world)) {
            self.close_analysis();
        }
        let new_seed = !previous.is_some_and(|old| old.same_seed(world));
        if previous != Some(world) {
            self.invalidate(world, cx);
            self.details = None;
            self.world = Some(world);
            self.ruler.clear();
            self.pin = self.pin.filter(|_| !new_seed);
            self.load_spawn(previous, cx);
        }
        self.record_generated_seed(new_seed, cx);
        self.load_profile(cx);
        self.error = None;
        self.zoom_target = None;
        self.camera.move_to(center.map(f64::from));
        self.apply_tint(cx);
        self.refresh(cx);
    }
    fn invalidate(&mut self, world: World, cx: &mut App) {
        let same_map = self.world.is_some_and(|old| old.same_map(world));
        if same_map {
            self.tiles.reset_markers();
        } else {
            self.tiles.clear(cx);
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/frontend/lab/src/lab.rs"]
mod tests;
