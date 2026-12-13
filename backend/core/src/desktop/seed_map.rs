//! The desktop data scope for seed map queries.

use super::data::DataRoot;
use discovery::Rect;
use ores::{OreChunk, OreKind};
use profile::VersionProfile;
use structure::{Container, Insight, loot::Loot};
use underground::Volume;

pub mod history;

pub use axlauncher_seed_map::{
    Block, Dimension, Feature, InvalidSlice, LANES, Layers, Layout, Marker, Part, Region,
    TILE_SIZE, Tile, WORLD_LIMIT, World, discovery, ores, profile, structure, underground,
    versions, world_import,
};

/// An active worker lane that accepts the desktop session's data root.
pub struct Renderer(axlauncher_seed_map::Renderer);

impl Renderer {
    pub fn acquire(lane: usize) -> Result<Self, InvalidSlice> {
        axlauncher_seed_map::Renderer::acquire(lane).map(Self)
    }

    pub async fn render(
        &self,
        root: &DataRoot,
        world: World,
        region: Region,
    ) -> Result<Tile, InvalidSlice> {
        self.0.render(&root.0, world, region).await
    }

    pub async fn markers(
        &self,
        root: &DataRoot,
        world: World,
        region: Region,
    ) -> Result<Vec<Marker>, InvalidSlice> {
        self.0.markers(&root.0, world, region).await
    }

    pub async fn spawn(
        &self,
        root: &DataRoot,
        world: World,
    ) -> Result<Option<[i32; 2]>, InvalidSlice> {
        self.0.spawn(&root.0, world).await
    }

    pub async fn profile(
        &self,
        root: &DataRoot,
        version: &str,
    ) -> Result<VersionProfile, InvalidSlice> {
        self.0.profile(&root.0, version).await
    }

    pub async fn structure(
        &self,
        root: &DataRoot,
        world: World,
        marker: Marker,
    ) -> Result<Layout, String> {
        self.0.structure(&root.0, world, marker).await
    }

    pub async fn insight(
        &self,
        root: &DataRoot,
        world: World,
        marker: Marker,
    ) -> Result<Insight, String> {
        self.0.insight(&root.0, world, marker).await
    }

    pub async fn loot(
        &self,
        root: &DataRoot,
        world: World,
        marker: Marker,
        container: &Container,
    ) -> Result<Loot, String> {
        self.0.loot(&root.0, world, marker, container).await
    }

    pub async fn structures_in(
        &self,
        root: &DataRoot,
        world: World,
        region: Region,
        rect: Rect,
        kinds: &[Feature],
    ) -> Result<Vec<Marker>, InvalidSlice> {
        self.0
            .structures_in(&root.0, world, region, rect, kinds)
            .await
    }

    pub async fn ores(
        &self,
        root: &DataRoot,
        world: World,
        chunk: [i32; 2],
        kinds: &[OreKind],
    ) -> Result<OreChunk, InvalidSlice> {
        self.0.ores(&root.0, world, chunk, kinds).await
    }

    pub async fn underground_chunk(
        &self,
        root: &DataRoot,
        world: World,
        at: [i32; 2],
    ) -> Result<Volume, InvalidSlice> {
        self.0.underground_chunk(&root.0, world, at).await
    }
}
