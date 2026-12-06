// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::Target;
use axlauncher_domain::content::ProjectRef;
use axlauncher_spi::curseforge::{Mod, ModLoaderType};
use std::collections::{BTreeMap, BTreeSet};

use super::{Batch, CurseForgeCatalog, channel, project_id};
use crate::ProjectReplacement;

pub(crate) async fn fetch_project(
    catalog: &impl CurseForgeCatalog,
    reference: ProjectRef,
    targets: Vec<Target>,
) -> Option<ProjectReplacement> {
    let id = project_id(&reference).ok()?;
    let project = catalog
        .projects(&[id])
        .await
        .ok()?
        .into_iter()
        .find(|project| project.id == id)?;
    let mut batch = Batch::default();
    batch
        .add_projects(catalog, BTreeMap::from([(id, targets)]), vec![project])
        .await
        .ok()?;
    batch.into_replacement()
}

pub(super) fn compatible_ids(
    project: &Mod,
    target: &Target,
    loaders: &[ModLoaderType],
) -> Vec<u32> {
    project
        .latest_files_indexes
        .iter()
        .filter(|entry| {
            entry.game_version == target.minecraft()
                && entry
                    .mod_loader
                    .is_some_and(|loader| loaders.iter().any(|kind| *kind as u8 == loader))
                && channel(Some(entry.release_type))
                    .is_some_and(|channel| channel <= target.channel())
        })
        .map(|entry| entry.file_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub(super) fn target_file_ids(project: &Mod, targets: Vec<Target>) -> Vec<(Target, Vec<u32>)> {
    targets
        .into_iter()
        .map(|target| {
            let ids = compatible_ids(project, &target, &crate::targets::curseforge(&target));
            (target, ids)
        })
        .collect()
}
