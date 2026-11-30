// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{ProjectRef, Target};

use super::{Batch, Catalog, DesktopCurseForge, project_id};
use crate::desktop::content::ProjectReplacement;

pub(in crate::desktop::events::content) async fn fetch_project(
    reference: ProjectRef,
    targets: Vec<Target>,
) -> Option<ProjectReplacement> {
    let catalog = DesktopCurseForge;
    let id = project_id(&reference).ok()?;
    let project = catalog
        .projects(&[id])
        .await
        .ok()?
        .into_iter()
        .find(|project| project.id == id)?;
    let mut batch = Batch::default();
    batch
        .add_project(&catalog, project, reference, targets)
        .await
        .ok()?;
    batch.into_replacement()
}
