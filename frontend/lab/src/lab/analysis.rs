// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Area analysis for a right-dragged rectangle: mineral counts and container loot search.

mod minerals;
mod results;
mod search;
mod view;

use super::{Lab, Mode, features};
use axlauncher_core::desktop::{
    data::DataRoot,
    seed_map::{
        Dimension, Feature, World,
        discovery::Rect,
        ores::{ORE_MIN_VERSION, OreKind},
    },
};
use axlauncher_ui::{AppContext, Context, Entity, EventEmitter, InputState, Task, Window};

/// Mineral counting scans at most this many chunks, like the original.
pub(super) const ORE_MAX_CHUNKS: i64 = 16_536;
/// Loot search covers at most this many chunks.
pub(super) const LOOT_MAX_CHUNKS: i64 = 262_144;
/// The first release with the 1.18 world height.
const TALL_WORLD_VERSION: i32 = 11800;

/// Ores the mineral count offers; stone variants are not minerals.
const MINERALS: [OreKind; 13] = [
    OreKind::Diamond,
    OreKind::Iron,
    OreKind::IronVein,
    OreKind::Copper,
    OreKind::CopperVein,
    OreKind::Gold,
    OreKind::Redstone,
    OreKind::Lapis,
    OreKind::Coal,
    OreKind::Netherite,
    OreKind::Emerald,
    OreKind::Quartz,
    OreKind::NetherGold,
];

/// Structures whose containers the loot search reads.
const LOOT_STRUCTURES: [Feature; 13] = [
    Feature::Outpost,
    Feature::Shipwreck,
    Feature::AncientCity,
    Feature::RuinedPortal,
    Feature::Stronghold,
    Feature::DesertPyramid,
    Feature::JungleTemple,
    Feature::Igloo,
    Feature::BuriedTreasure,
    Feature::Fortress,
    Feature::Bastion,
    Feature::EndCity,
    Feature::AbandonedCamp,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum AreaTab {
    #[default]
    Ores,
    Loot,
}

/// How the last run ended; `Running` keeps partial results on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Status {
    #[default]
    Idle,
    Running,
    Complete,
    Canceled,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Progress {
    pub done: f64,
    pub total: usize,
    /// Loot search first finds structures, then reads their containers.
    pub discovering: bool,
}

/// What an analysis reads besides the area: world, offered ores and structures.
#[derive(Clone)]
pub(super) struct Scope {
    pub root: DataRoot,
    pub world: World,
    pub minerals: Vec<OreKind>,
    pub heights: [i32; 2],
    pub structures: Vec<Feature>,
}

#[derive(Default)]
pub(super) struct Area {
    pub drag: Option<[[i32; 2]; 2]>,
    pub selected: Option<[[i32; 2]; 2]>,
    pub panel: Option<Entity<AreaPanel>>,
}

enum AnalysisAction {
    Close,
    Locate([i32; 2]),
}
impl EventEmitter<AnalysisAction> for AreaPanel {}

pub(super) struct AreaPanel {
    items: Entity<std::sync::Arc<super::items::Items>>,
    rect: Rect,
    scope: Scope,
    tab: AreaTab,
    min_y: Entity<InputState>,
    max_y: Entity<InputState>,
    query: Entity<InputState>,
    generation: u64,
    task: Option<Task<()>>,
    status: Status,
    progress: Progress,
    ores: Option<minerals::Tally>,
    loot: Option<search::Tally>,
}

/// Chunks the rectangle touches.
pub(super) fn chunk_count([min, max]: Rect) -> i64 {
    let span = |low: i32, high: i32| i64::from(high.div_euclid(16) - low.div_euclid(16) + 1);
    span(min[0], max[0]) * span(min[1], max[1])
}

fn heights(world: World) -> [i32; 2] {
    match world.dimension() {
        Dimension::Nether => [0, 127],
        Dimension::Overworld if world.version_code() >= TALL_WORLD_VERSION => [-64, 319],
        _ => [0, 255],
    }
}

impl Lab {
    /// Whether the split shows a side pane: structure details or area analysis.
    pub(super) fn side_open(&self) -> bool {
        self.details.is_some() || self.area.panel.is_some()
    }

    fn analysis_scope(&self, cx: &axlauncher_ui::App) -> Option<Scope> {
        let (root, world) = (self.root.clone()?, self.world?);
        let minerals = if world.version_code() >= ORE_MIN_VERSION {
            let available = self.available_ores(cx);
            MINERALS
                .into_iter()
                .filter(|kind| available.contains(kind))
                .collect()
        } else {
            Vec::new()
        };
        let structures = features::choices(self.dimension)
            .iter()
            .copied()
            .filter(|kind| LOOT_STRUCTURES.contains(kind) && self.feature_supported(*kind, cx))
            .collect();
        Some(Scope {
            root,
            world,
            minerals,
            heights: heights(world),
            structures,
        })
    }

    /// Opens the analysis pane for the selected rectangle.
    pub(super) fn open_analysis(
        &mut self,
        rect: Rect,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(scope) = self.analysis_scope(cx) else {
            return;
        };
        let panel = cx.new(|cx| AreaPanel::new(self.items.clone(), rect, scope, window, cx));
        cx.subscribe_in(&panel, window, Self::analysis_action)
            .detach();
        self.area.panel = Some(panel);
    }

    fn analysis_action(
        &mut self,
        panel: &Entity<AreaPanel>,
        action: &AnalysisAction,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.area.panel.as_ref() != Some(panel) {
            return;
        }
        match *action {
            AnalysisAction::Close => {
                self.close_analysis();
                cx.notify();
            }
            AnalysisAction::Locate(at) => self.locate_chest(at, window, cx),
        }
    }

    /// Clears the selection and its pane when the world it analyzed changes.
    pub(super) fn close_analysis(&mut self) {
        self.area.selected = None;
        self.area.panel = None;
    }

    pub(super) fn cancel_analysis(&self, cx: &mut Context<'_, Self>) {
        if let Some(panel) = &self.area.panel {
            panel.update(cx, AreaPanel::cancel);
        }
    }

    fn locate_chest(&mut self, at: [i32; 2], window: &mut Window, cx: &mut Context<'_, Self>) {
        self.center_on(at, window, cx);
        self.pin = Some(at);
        self.pick = super::Pick::Point;
        cx.notify();
    }

    /// Analysis reads structures and ores, so it closes outside structure and ore modes.
    pub(super) fn analysis_allowed(&self) -> bool {
        self.mode != Mode::Underground
    }
}

impl AreaPanel {
    fn new(
        items: Entity<std::sync::Arc<super::items::Items>>,
        rect: Rect,
        scope: Scope,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let [low, high] = scope.heights;
        let mut field = |value: String, cx: &mut Context<'_, Self>| {
            cx.new(|cx| InputState::new(window, cx).default_value(value))
        };
        let min_y = field(low.to_string(), cx);
        let max_y = field(high.to_string(), cx);
        let placeholder = crate::i18n::tr(cx, "seed-map.area.query");
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        cx.subscribe(&query, Self::query_event).detach();
        Self {
            items,
            rect,
            scope,
            tab: AreaTab::default(),
            min_y,
            max_y,
            query,
            generation: 0,
            task: None,
            status: Status::Idle,
            progress: Progress::default(),
            ores: None,
            loot: None,
        }
    }

    fn query_event(
        &mut self,
        _: Entity<InputState>,
        event: &axlauncher_ui::InputEvent,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(event, axlauncher_ui::InputEvent::PressEnter { .. }) {
            self.run(cx);
        }
    }

    fn busy(&self) -> bool {
        self.status == Status::Running
    }

    fn max_chunks(&self) -> i64 {
        match self.tab {
            AreaTab::Ores => ORE_MAX_CHUNKS,
            AreaTab::Loot => LOOT_MAX_CHUNKS,
        }
    }

    fn too_large(&self) -> bool {
        chunk_count(self.rect) > self.max_chunks()
    }

    /// The typed height range when both ends are integers inside the world.
    fn range(&self, cx: &axlauncher_ui::App) -> Option<[i32; 2]> {
        let read = |field: &Entity<InputState>| field.read(cx).value().trim().parse::<i32>().ok();
        let (low, high) = (read(&self.min_y)?, read(&self.max_y)?);
        let [floor, ceiling] = self.scope.heights;
        (low >= floor && high <= ceiling && low <= high).then_some([low, high])
    }

    fn run(&mut self, cx: &mut Context<'_, Self>) {
        if self.busy() || self.too_large() {
            return;
        }
        match self.tab {
            AreaTab::Ores => self.count_minerals(cx),
            AreaTab::Loot => self.search_loot(cx),
        }
    }

    /// Cancels the active run and keeps the results received so far.
    fn cancel(&mut self, cx: &mut Context<'_, Self>) {
        if self.busy() {
            drop(self.task.take());
            self.generation += 1;
            self.status = Status::Canceled;
            cx.notify();
        }
    }

    fn track(&mut self, task: Task<()>) {
        self.task = Some(task);
    }

    /// Starts a run and returns its generation; replies from older runs are dropped.
    fn begin(&mut self, total: usize, discovering: bool) -> u64 {
        self.generation += 1;
        self.status = Status::Running;
        self.progress = Progress {
            done: 0.,
            total,
            discovering,
        };
        self.generation
    }

    fn feature_label(kind: Feature, cx: &axlauncher_ui::App) -> &'static str {
        features::label(kind, cx)
    }
}

#[cfg(test)]
#[path = "../../../../tests/frontend/lab/src/lab/analysis.rs"]
mod tests;
