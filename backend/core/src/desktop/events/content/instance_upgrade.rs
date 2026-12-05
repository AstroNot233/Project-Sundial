// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Coordinates upgrade planning and prepares the selected mods in private staging.

use std::collections::HashSet;
use std::io;

use axlauncher_content_index::{ContentIndex, hash_file};
use axlauncher_instance_content::{
    operations::plan_upgrade_mods,
    targets::{self, GameTarget},
};
use axlauncher_state::profile::{self, Game, ResourceKind, StagedProfile};

use super::{
    ContentError, ContentInstance, DesktopContent, DirectoryHold, InstanceUpgradeMod,
    OperationError, RemoteCoverage, round,
};

impl DesktopContent {
    pub(in crate::desktop) fn upgrade_source_profile(
        &self,
        instance: &ContentInstance,
    ) -> Result<profile::Profile, ContentError> {
        if !instance.belongs_to(&self.data) {
            return Err(ContentError::InstanceChanged);
        }
        instance.workspace_profile()
    }

    /// Holds source files against launcher mutations and game launches.
    pub(in crate::desktop) fn hold_upgrade_source(
        &self,
        instance: &ContentInstance,
    ) -> Result<(DirectoryHold, DirectoryHold), OperationError> {
        if !instance.belongs_to(&self.data) {
            return Err(OperationError::InstanceChanged);
        }
        let directory = instance.game_directory();
        let operation = self.tasks.admit_operation(directory)?;
        self.tasks.quiesce_for_operation(directory)?;
        let write = self.tasks.hold_mutation(directory)?;
        Ok((write, operation))
    }

    pub(in crate::desktop) async fn plan_upgrade_mods(
        &self,
        instance: &ContentInstance,
        game: &Game,
    ) -> Result<(Vec<InstanceUpgradeMod>, bool), ContentError> {
        let target = targets::target(&GameTarget {
            minecraft: game.minecraft.clone(),
            loader: game.loader.as_ref().map(|loader| loader.kind.clone()),
        });
        let (entries, coverage) =
            round::upgrade_entries(&self.data, instance, target.clone()).await?;
        let catalog_incomplete = target.is_some()
            && matches!(
                coverage,
                RemoteCoverage::TimedOut
                    | RemoteCoverage::Offline
                    | RemoteCoverage::RateLimited { .. }
                    | RemoteCoverage::IndexUnavailable
            );
        let mods = plan_upgrade_mods(
            &ContentIndex::new(&self.data),
            entries
                .into_iter()
                .filter(|entry| entry.kind() == ResourceKind::Mod)
                .collect(),
            target.as_ref(),
            game.is_vanilla(),
            catalog_incomplete,
            |name| profile::ContentDestination::Mods.accepts(name),
        )
        .map_err(|error| ContentError::Catalog(error.to_string()))?;
        let partial = catalog_incomplete && mods.iter().any(InstanceUpgradeMod::keeps_unverified);
        Ok((mods, partial))
    }
}

/// A changed mod invalidates an upgrade preview before any replacements are applied.
pub(in crate::desktop) fn verify_upgrade_mods(
    staged: &StagedProfile,
    mods: &[InstanceUpgradeMod],
) -> io::Result<()> {
    let copied = profile::scan_kind(staged.directory(), ResourceKind::Mod)?;
    let paths: HashSet<_> = copied
        .iter()
        .map(|resource| resource.relative_path.as_str())
        .collect();
    if paths.len() != mods.len() || mods.iter().any(|item| !paths.contains(item.path())) {
        return Err(changed_inventory());
    }
    for item in mods {
        let path = staged
            .upgrade_mod_path(item.path())
            .map_err(io::Error::other)?;
        let actual = hash_file(&path, || false).map_err(io::Error::other)?;
        if item.sha1() != Some(&actual.sha1) {
            return Err(changed_inventory());
        }
    }
    Ok(())
}

fn changed_inventory() -> io::Error {
    io::Error::other("The source mods changed or could not be read. Preview the upgrade again.")
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/core/src/desktop/events/content/instance_upgrade.rs"]
mod tests;
