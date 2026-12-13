// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Cubiomes uses the same verified image and request lifetime as other workers.

use crate::{Event, Image, Service, WorkerKind};
use axlauncher_storage::{DataDir, WorkerLibrary};
use std::{path::PathBuf, sync::OnceLock};

pub(crate) const IMAGE: Image = Image::new(
    WorkerLibrary::SeedMap,
    include_bytes!(env!("AXLAUNCHER_SEED_MAP_IMAGE")),
);
// The C worker processes requests serially. Independent slots bound parallel tile work.
pub const LANES: usize = 3;
static WORKERS: OnceLock<[Service<Reply>; LANES]> = OnceLock::new();

pub(crate) fn configure(executable: Result<PathBuf, String>) {
    WORKERS.get_or_init(|| {
        std::array::from_fn(|_| Service::new(WorkerKind::SeedMap, IMAGE, executable.clone()))
    });
}

pub(crate) fn close() {
    for worker in WORKERS.get().into_iter().flatten() {
        worker.close();
    }
}

pub(crate) fn reap() {
    for worker in WORKERS.get().into_iter().flatten() {
        worker.close_and_wait();
    }
}

#[derive(serde::Serialize)]
pub struct Tile {
    // JSON numbers in cJSON cannot represent every Java long.
    pub seed: String,
    /// Cubiomes generator flags; bit 0 selects Large Biomes.
    pub flags: i32,
    pub feature: u32,
    pub markers_only: bool,
    pub version: i32,
    pub dimension: i32,
    pub x: i32,
    pub z: i32,
    pub scale: i32,
    pub width: i32,
    pub height: i32,
    pub elevation: i32,
    pub terrain: bool,
    pub contours: bool,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Reply {
    Tile {
        pixels: String,
        markers: Vec<[i32; 4]>,
    },
    Details {
        details: serde_json::Value,
    },
    Result {
        result: serde_json::Value,
    },
}

pub struct Renderer {
    worker: &'static Service<Reply>,
    _lease: crate::Lease<'static, Reply>,
}

impl Renderer {
    pub fn acquire(lane: usize) -> Result<Self, String> {
        let worker = WORKERS
            .get()
            .and_then(|workers| workers.get(lane))
            .ok_or("Seed map worker is unavailable")?;
        Ok(Self {
            worker,
            _lease: worker.hold(),
        })
    }

    pub async fn details(
        &self,
        data: &DataDir,
        command: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        match receive(self.worker.request(data, command)?).await? {
            Reply::Details { details } => Ok(details),
            _ => Err("Expected structure details".into()),
        }
    }

    /// Runs a named operation such as `profile`, `ores`, `loot`, `underground` or `chunk`.
    pub async fn call(
        &self,
        data: &DataDir,
        command: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        match receive(self.worker.request(data, command)?).await? {
            Reply::Result { result } => Ok(result),
            _ => Err("Expected a seed map result".into()),
        }
    }

    /// Each tile carries interleaved red, green, blue and biome ID bytes.
    pub async fn render(
        &self,
        data: &DataDir,
        tile: Tile,
    ) -> Result<(Vec<u8>, Vec<[i32; 4]>), String> {
        let Reply::Tile { pixels, markers } = receive(self.worker.request(data, tile)?).await?
        else {
            return Err("Expected a map tile".into());
        };
        Ok((
            hex::decode(pixels).map_err(|error| error.to_string())?,
            markers,
        ))
    }
}

async fn receive(mut request: crate::Request<Reply>) -> Result<Reply, String> {
    let mut tile_reply = None;
    loop {
        match request.next().await {
            Some(Event::Reply(reply)) => tile_reply = Some(reply),
            Some(Event::Finished(result)) => {
                result?;
                return tile_reply.ok_or_else(|| "Missing seed map reply".into());
            }
            Some(Event::Disconnected) | None => {
                return Err("Seed map worker disconnected".into());
            }
        }
    }
}
