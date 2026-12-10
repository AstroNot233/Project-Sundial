// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop application services and their wiring ports.

use std::future::Future;
use std::num::NonZeroU16;

#[path = "desktop/accounts/service.rs"]
pub mod accounts;
#[path = "bootstrap.rs"]
pub mod bootstrap;
pub mod content_catalog;
#[path = "desktop_data.rs"]
pub mod data;
#[path = "desktop_discovery.rs"]
pub mod discovery;
#[path = "desktop/instance_settings/directory.rs"]
pub mod instance_queries;
pub use content_catalog::desktop_service as curseforge;
pub use content_catalog::modrinth_service as modrinth;
pub use launching::{diagnostics, log_share};
#[path = "downloads/center.rs"]
mod download_center;
#[path = "downloads/options.rs"]
mod download_options;
#[path = "downloads/task.rs"]
mod download_task;
#[path = "downloads/downloader.rs"]
mod download_transfer;
#[path = "downloads/contract.rs"]
pub mod downloads;
pub mod events;
#[path = "desktop/installation/service.rs"]
pub mod installation;
#[path = "desktop/instance_model/identity.rs"]
mod instance_identity;
#[path = "desktop/instance_model/model.rs"]
pub mod instance_model;
mod instance_pack;
#[path = "desktop/instance_settings/tree_commands.rs"]
mod instance_pipeline;
#[path = "desktop/instance_settings/selection.rs"]
mod instance_selection;
pub mod instance_settings;
mod instance_snapshot;
pub mod instances;
pub mod java;
pub mod launching;
#[path = "desktop/modpacks/service.rs"]
pub mod modpacks;
#[path = "desktop/workspace_relocation.rs"]
pub mod workspace_relocation;
pub use content_catalog::images as project_images;
pub mod settings;
pub mod system_access;

pub use events::content;

const EVENT_SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN.saturating_add(1);

/// A desktop worker runs one operation with its own Tokio I/O driver.
fn on_worker<T>(operation: impl Future<Output = T>) -> std::io::Result<T> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    Ok(runtime.block_on(operation))
}
