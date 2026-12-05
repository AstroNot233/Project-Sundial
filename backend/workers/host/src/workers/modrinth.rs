//! Desktop client and wire protocol for the embedded Modrinth catalog.

use axlauncher_spi::modrinth::{CatalogError, Operation, Payload};
use serde::{Deserialize, Serialize};

#[path = "modrinth_batches.rs"]
mod batches;
#[path = "modrinth_client.rs"]
mod client;

pub use client::{DesktopModrinth, ModrinthLease};
pub(crate) use client::{configure, take_workers};

/// The catalog wire format evolves explicitly with the embedded image.
#[derive(Debug, Serialize, Deserialize)]
pub enum Command {
    V1(Operation),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Reply {
    cooldown_seconds: Option<u32>,
    result: Result<Payload, CatalogError>,
}

impl Reply {
    pub fn new(cooldown_seconds: Option<u32>, result: Result<Payload, CatalogError>) -> Self {
        Self {
            cooldown_seconds,
            result,
        }
    }

    pub fn into_parts(self) -> (Option<u32>, Result<Payload, CatalogError>) {
        (self.cooldown_seconds, self.result)
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/workers/host/src/workers/modrinth.rs"]
mod tests;
