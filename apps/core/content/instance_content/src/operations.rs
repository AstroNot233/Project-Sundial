// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

mod candidates;
mod downloads;
mod instance_upgrade;
mod naming;
mod published;
mod selection;
mod target_versions;

pub use crate::listing::{VersionSelection, VersionSelectionError};
pub use crate::modrinth::primary_file;
pub use candidates::{
    CandidateError, CandidateScope, VersionCandidate, VersionCursor, VersionPage, VersionQuery,
    candidates,
};
pub use downloads::DownloadSource;
pub use instance_upgrade::{
    InstanceUpgradeMod, InstanceUpgradeModAction, InstanceUpgradeModReason,
    override_upgrade_blocker, plan_upgrade_mods,
};
pub use naming::replacement_name;
pub use published::{PublishedVersion, published_versions};
pub(crate) use published::{VersionLookup, VersionLookupError, lookup_versions};
pub use selection::{ChannelPolicy, pick_version};
pub use target_versions::compatible_versions;
