// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The underground X-ray fly view: chunk streaming around the camera, then a CPU-rendered frame.

mod fly;
mod mesh;
mod raster;
mod textures;
mod view;

use super::Lab;
use axlauncher_core::desktop::{
    data::DataRoot,
    seed_map::{
        InvalidSlice, Renderer, World,
        underground::{Volume, vertical_range},
    },
};
use axlauncher_ui::{
    AppContext, Bounds, Context, Entity, EventEmitter, FocusHandle, Pixels, Point, RenderImage,
    Task,
};
use raster::{Camera, ChunkFaces};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::Instant,
};
use textures::Textures;

/// Chunks within this many chunks of the camera load, nearest first.
const RADIUS: i32 = 12;
/// The world border in blocks, for the last chunk that may load.
const BORDER: i32 = 29_999_984;
/// The original view started 16 blocks above Y 0.
const START_Y: i32 = 16;
const ALL_LAYERS: u8 = 0b11_1111;

/// One loaded chunk: its faces for drawing and its blocks for aiming.
struct Loaded {
    faces: Arc<ChunkFaces>,
    volume: Arc<Volume>,
}

struct Exit;
impl EventEmitter<Exit> for Fly {}

pub(super) struct Fly {
    root: DataRoot,
    world: World,
    textures: Option<Arc<Textures>>,
    chunks: HashMap<[i32; 2], Loaded>,
    loading: Option<[i32; 2]>,
    chunk_task: Option<Task<()>>,
    failed: Option<[i32; 2]>,
    generation: u64,
    camera: Camera,
    ready: bool,
    no_air: bool,
    layers: u8,
    speed: f32,
    keys: HashSet<&'static str>,
    tick: Option<Instant>,
    ticking: bool,
    look: Option<Point<Pixels>>,
    explored: bool,
    image: Option<Arc<RenderImage>>,
    rendering: bool,
    dirty: bool,
    viewport: Rc<Cell<Bounds<Pixels>>>,
    focus: FocusHandle,
}

/// Chunk origins in block coordinates within the radius, nearest the camera first.
fn queue(at: [f64; 3]) -> Vec<[i32; 2]> {
    let chunk = |v: f64| ((v / 16.).floor() as i32).clamp(-1_875_000, 1_874_999);
    let (cx, cz) = (chunk(at[0]), chunk(at[2]));
    let offsets = (-RADIUS..=RADIUS).flat_map(|dx| (-RADIUS..=RADIUS).map(move |dz| (dx, dz)));
    let mut chunks = offsets
        .filter(|(dx, dz)| dx * dx + dz * dz <= RADIUS * RADIUS)
        .map(|(dx, dz)| [(cx + dx) * 16, (cz + dz) * 16])
        .filter(|origin| origin.iter().all(|v| (-30_000_000..=BORDER).contains(v)))
        .collect::<Vec<_>>();
    let distance = |[x, z]: [i32; 2]| {
        (f64::from(x) + 8. - at[0]).powi(2) + (f64::from(z) + 8. - at[2]).powi(2)
    };
    chunks.sort_by(|a, b| distance(*a).total_cmp(&distance(*b)).then(a.cmp(b)));
    chunks
}

/// Faces with their textures and bounds, ready for the rasterizer.
fn prepare(volume: &Volume, world: World, textures: &Textures) -> (ChunkFaces, Option<[f64; 3]>) {
    let nether = world.dimension() == axlauncher_core::desktop::seed_map::Dimension::Nether;
    let built = mesh::build(volume, nether, START_Y);
    let axis = |side: u8| usize::from(side / 2);
    let texture_ids = built
        .faces
        .iter()
        .map(|face| textures.texture(face.block, axis(face.side)))
        .collect();
    let [x, y, z] = volume.origin;
    let height = i32::try_from(volume.height).unwrap_or(i32::MAX);
    let faces = ChunkFaces {
        faces: built.faces,
        textures: texture_ids,
        min: [x + 1, y, z + 1],
        max: [x + 17, y + height, z + 17],
    };
    (faces, built.spawn)
}

type Generated = Result<(Volume, ChunkFaces, Option<[f64; 3]>), InvalidSlice>;

async fn generate(
    root: DataRoot,
    world: World,
    origin: [i32; 2],
    textures: Arc<Textures>,
) -> Generated {
    let volume = Renderer::acquire(0)?
        .underground_chunk(&root, world, origin)
        .await?;
    let (faces, spawn) = prepare(&volume, world, &textures);
    Ok((volume, faces, spawn))
}

impl Fly {
    pub(super) fn new(
        root: DataRoot,
        world: World,
        center: [f64; 2],
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let [low, high] = vertical_range(world);
        let y = f64::from(START_Y.clamp(low, high - 2));
        let job = cx.background_spawn(async move { Textures::load() });
        cx.spawn(async move |view, cx| {
            let loaded = job.await;
            let update = view.update(cx, |fly, cx| fly.textures_loaded(loaded, cx));
            update.unwrap_or_else(|error| tracing::debug!(%error, "Underground view closed"));
        })
        .detach();
        cx.on_release(|fly, cx| fly.discard(cx)).detach();
        Self {
            root,
            world,
            textures: None,
            chunks: HashMap::new(),
            loading: None,
            chunk_task: None,
            failed: None,
            generation: 0,
            camera: Camera {
                at: [center[0], y, center[1]],
                yaw: 0.,
                pitch: 0.,
            },
            ready: false,
            no_air: false,
            layers: ALL_LAYERS,
            speed: fly::DEFAULT_SPEED,
            keys: HashSet::new(),
            tick: None,
            ticking: false,
            look: None,
            explored: false,
            image: None,
            rendering: false,
            dirty: true,
            viewport: Rc::default(),
            focus: cx.focus_handle(),
        }
    }

    pub(super) fn world(&self) -> World {
        self.world
    }

    fn textures_loaded(
        &mut self,
        loaded: image::ImageResult<Textures>,
        cx: &mut Context<'_, Self>,
    ) {
        match loaded {
            Ok(textures) => self.textures = Some(Arc::new(textures)),
            Err(error) => {
                tracing::warn!(%error, "Could not decode underground textures");
                self.failed = Some([0, 0]);
            }
        }
        self.pump(cx);
        cx.notify();
    }

    fn discard(&mut self, cx: &mut axlauncher_ui::App) {
        if let Some(image) = self.image.take() {
            cx.drop_image(image, None);
        }
    }

    /// Drops chunks that left the radius and starts the nearest missing one.
    fn pump(&mut self, cx: &mut Context<'_, Self>) {
        let wanted = queue(self.camera.at);
        let keep = wanted.iter().copied().collect::<HashSet<_>>();
        let before = self.chunks.len();
        self.chunks.retain(|origin, _| keep.contains(origin));
        self.dirty |= before != self.chunks.len();
        if self.loading.is_some() || self.failed.is_some() {
            return;
        }
        let missing = wanted.into_iter().find(|o| !self.chunks.contains_key(o));
        let (Some(textures), Some(next)) = (self.textures.clone(), missing) else {
            return;
        };
        self.loading = Some(next);
        let generation = self.generation;
        let job = cx.background_spawn(generate(self.root.clone(), self.world, next, textures));
        self.chunk_task = Some(cx.spawn(async move |view, cx| {
            let generated = job.await;
            let update = view.update(cx, |fly, cx| fly.generated(generation, next, generated, cx));
            update.unwrap_or_else(|error| tracing::debug!(%error, "Underground view closed"));
        }));
        cx.notify();
    }

    fn generated(
        &mut self,
        generation: u64,
        origin: [i32; 2],
        generated: Generated,
        cx: &mut Context<'_, Self>,
    ) {
        if generation != self.generation {
            return;
        }
        self.loading = None;
        match generated {
            Ok((volume, faces, spawn)) => self.insert(origin, volume, faces, spawn),
            Err(error) => {
                tracing::warn!(?error, "Could not generate an underground chunk");
                self.failed = Some(origin);
            }
        }
        self.pump(cx);
        cx.notify();
    }

    /// The first chunk places the camera in the open space nearest the start height.
    fn insert(
        &mut self,
        origin: [i32; 2],
        volume: Volume,
        faces: ChunkFaces,
        spawn: Option<[f64; 3]>,
    ) {
        if !self.ready {
            self.no_air = spawn.is_none();
            self.camera.at = spawn.unwrap_or(self.camera.at);
            self.ready = true;
        }
        let loaded = Loaded {
            faces: Arc::new(faces),
            volume: Arc::new(volume),
        };
        self.chunks.insert(origin, loaded);
        self.dirty = true;
    }

    fn retry(&mut self, cx: &mut Context<'_, Self>) {
        self.failed = None;
        self.generation += 1;
        self.loading = None;
        self.pump(cx);
    }

    fn truncated(&self) -> bool {
        self.chunks.values().any(|chunk| chunk.volume.truncated)
    }

    fn generating(&self) -> bool {
        self.failed.is_none() && (self.loading.is_some() || self.textures.is_none())
    }

    fn close(&self, cx: &mut Context<'_, Self>) {
        cx.emit(Exit);
    }
}

impl Lab {
    /// Keeps one fly view for the current world while underground mode is shown.
    pub(super) fn sync_underground(
        &mut self,
        window: &axlauncher_ui::Window,
        cx: &mut Context<'_, Self>,
    ) {
        let wanted = self.mode == super::Mode::Underground;
        let Some((root, world)) = self.root.clone().zip(self.world).filter(|_| wanted) else {
            self.underground = None;
            return;
        };
        let current = self
            .underground
            .as_ref()
            .is_some_and(|fly| fly.read(cx).world().same_ores(world));
        if current {
            return;
        }
        let center = self.camera.center;
        let fly = cx.new(|cx| Fly::new(root, world, center, cx));
        cx.subscribe_in(&fly, window, |lab, _, _, window, cx| {
            lab.set_mode(super::Mode::Structures, window, cx)
        })
        .detach();
        self.underground = Some(fly);
    }
}

/// Keeps the entity type nameable from the lab's field without exposing internals.
pub(super) type FlyView = Entity<Fly>;
