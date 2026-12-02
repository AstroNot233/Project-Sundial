// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Coordinates upgrade planning and prepares the selected mods in private staging.

use std::collections::HashSet;
use std::io;

use axlauncher_content_index::{ContentIndex, VersionRecord, hash_file};
use axlauncher_instance_content::{
    operations::{PublishedVersion, plan_upgrade_mods},
    targets::{self, GameTarget},
};
use axlauncher_state::profile::{self, Game, ResourceKind, StagedProfile};

use crate::desktop::downloads::for_pack;

use super::{
    ContentError, ContentInstance, DesktopContent, DirectoryHold, InstanceUpgradeMod,
    InstanceUpgradeModAction, OperationError, VersionRef, listing::read_profile, round,
    versions::fetch_versions,
};

impl DesktopContent {
    pub(in crate::desktop) fn upgrade_source_profile(
        &self,
        instance: &ContentInstance,
    ) -> Result<profile::Profile, ContentError> {
        if !instance.belongs_to(&self.data) {
            return Err(ContentError::InstanceChanged);
        }
        read_profile(instance)
    }

    /// Holds source files against launcher mutations and game launches.
    pub(in crate::desktop) fn hold_upgrade_source(
        &self,
        instance: &ContentInstance,
    ) -> Result<(DirectoryHold, DirectoryHold), OperationError> {
        if !instance.belongs_to(&self.data) {
            return Err(OperationError::InstanceChanged);
        }
        let directory = instance.directory();
        let operation = self.tasks.admit_operation(directory)?;
        self.tasks.quiesce_for_operation(directory)?;
        let write = self.tasks.hold_mutation(directory)?;
        Ok((write, operation))
    }

    pub(in crate::desktop) async fn plan_upgrade_mods(
        &self,
        instance: &ContentInstance,
        game: &Game,
    ) -> Result<Vec<InstanceUpgradeMod>, ContentError> {
        let target = targets::target(&GameTarget {
            minecraft: game.minecraft.clone(),
            loader: game.loader.as_ref().map(|loader| loader.kind.clone()),
        });
        let entries = round::upgrade_entries(&self.data, instance, target.clone()).await?;
        plan_upgrade_mods(
            &ContentIndex::new(&self.data),
            entries,
            target.as_ref(),
            game.is_vanilla(),
            profile::is_enabled_mod_filename,
        )
        .map_err(|error| ContentError::Catalog(error.to_string()))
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
        let path = staged.upgrade_mod_path(item.path())?;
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

/// Prepares the selected files in staging. Errors leave the source intact.
pub(in crate::desktop) async fn apply_upgrade_mods(
    data: &axlauncher_storage::DataDir,
    staged: &StagedProfile,
    mods: &[InstanceUpgradeMod],
) -> Result<(), String> {
    let references: Vec<_> = mods
        .iter()
        .filter_map(InstanceUpgradeMod::replacement)
        .map(|candidate| candidate.reference.clone())
        .collect();
    let versions = fetch_versions(data, &references).await;
    for item in mods {
        if let Some(candidate) = item.replacement() {
            let published = replacement(&versions, candidate)?;
            replace(data, staged, item.path(), published).await?;
        } else if matches!(item.action(), InstanceUpgradeModAction::Disable(_)) {
            staged
                .disable_upgrade_mod(item.path())
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn replacement<'a>(
    versions: &'a std::collections::BTreeMap<VersionRef, Result<PublishedVersion, String>>,
    candidate: &VersionRecord,
) -> Result<&'a PublishedVersion, String> {
    let published = versions
        .get(&candidate.reference)
        .ok_or_else(|| format!("The provider did not return {}.", candidate.label))?
        .as_ref()
        .map_err(Clone::clone)?;
    if !published.belongs_to(&candidate.project)
        || !profile::is_enabled_mod_filename(&published.file_name)
    {
        return Err(format!(
            "The provider returned an invalid mod file for {}.",
            candidate.label
        ));
    }
    Ok(published)
}

async fn replace(
    data: &axlauncher_storage::DataDir,
    staged: &StagedProfile,
    previous: &str,
    published: &PublishedVersion,
) -> Result<(), String> {
    let source = published
        .download
        .as_ref()
        .ok_or_else(|| format!("No verified download for {}.", published.record.label))?;
    let temporary = staged
        .stage_upgrade_download()
        .map_err(|error| error.to_string())?;
    let path = temporary.path().join(&published.file_name);
    source
        .download(&for_pack(data.clone(), source.origins), &path)
        .await
        .map_err(|error| error.to_string())?;
    staged
        .replace_upgrade_mod(previous, &published.file_name, &path)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "../../../../../../tests/apps/core/src/desktop/events/content/instance_upgrade.rs"]
mod tests;
