// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Native instances and launcher-private data in a registered Minecraft tree.

mod content;
mod discovery;
mod identification;
mod mutations;
mod publication;
mod root;
mod sidecar;
mod upgrade;

pub use content::ContentLocation;
pub use discovery::{Discovery, Instance, SettingsState, discover};
pub use identification::{Game, Loader, LoaderKind};
pub use mutations::{FolderEdits, record_playtime};
pub use publication::{StagedInstance, check_writable_tree};
pub use root::{validate_root, validate_workspace};
pub use sidecar::{Playtime, SettingChange, Settings, SidecarError};
pub use upgrade::{NativePackSource, NativePackUpgrade};
