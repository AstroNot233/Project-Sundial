// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use axlauncher_content_index::{ProjectRef, Target, VersionRecord};
use axlauncher_spi::curseforge::{Mod, ModLoaderType};

use super::{Batch, CurseForgeCatalog, Error, channel, newest, project_id};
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
        .add_project(catalog, project, reference, targets)
        .await
        .ok()?;
    batch.into_replacement()
}

pub(super) async fn compatible(
    catalog: &impl CurseForgeCatalog,
    project: &Mod,
    target: &Target,
) -> Result<Option<VersionRecord>, Error> {
    let loaders = crate::targets::curseforge(target);
    let ids = compatible_ids(project, target, &loaders);
    if ids.is_empty() {
        return Ok(None);
    }
    let candidates = catalog.files(&ids).await?;
    newest(candidates.iter().filter(|file| {
        file.is_available && file.mod_id == project.id && ids.binary_search(&file.id).is_ok()
    }))
    .map_err(Into::into)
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
