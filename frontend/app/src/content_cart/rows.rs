// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The install list rows: the projects a user picked, then the required
//! dependencies the background plan added for them.

use axlauncher_core::desktop::content::{ContentPlan, ProjectRef, UnresolvedReason};

use super::CartEntry;

/// Whether a row came from the user or from dependency resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowRole {
    Picked { checked: bool },
    Dependency,
}

/// The line under a row's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RowDetail {
    /// The plan for the current selection has not finished.
    Checking,
    /// The project is not part of the current selection.
    Unselected,
    /// A data pack, whose plan waits for the world chosen in review.
    ChooseWorld,
    Version(String),
    Enable,
    Installed,
    Unresolved(UnresolvedReason),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CartRow {
    pub(crate) project: ProjectRef,
    pub(crate) name: String,
    pub(crate) icon_url: Option<String>,
    pub(crate) role: RowRole,
    pub(crate) detail: RowDetail,
}

/// Lists the picked projects in list order, followed by the dependencies the
/// plan installs or enables for them.
pub(crate) fn cart_rows<'a>(
    entries: impl Iterator<Item = (&'a ProjectRef, &'a CartEntry)>,
    plan: Option<&ContentPlan>,
) -> Vec<CartRow> {
    let mut rows: Vec<_> = entries
        .map(|(project, entry)| CartRow {
            project: project.clone(),
            name: entry.name.clone(),
            icon_url: entry.icon_url.clone(),
            role: RowRole::Picked {
                checked: entry.checked,
            },
            detail: picked_detail(project, entry.checked, plan),
        })
        .collect();
    let Some(plan) = plan else { return rows };
    let installs = plan
        .installs()
        .map(|(project, version, _)| (project, RowDetail::Version(version.to_owned())));
    let enables = plan
        .enables()
        .map(|(project, _)| (project, RowDetail::Enable));
    for (project, detail) in installs.chain(enables) {
        if rows.iter().any(|row| &row.project == project) {
            continue;
        }
        rows.push(CartRow {
            project: project.clone(),
            name: plan
                .project_name(project)
                .unwrap_or(project.as_str())
                .to_owned(),
            icon_url: None,
            role: RowRole::Dependency,
            detail,
        });
    }
    rows
}

fn picked_detail(project: &ProjectRef, checked: bool, plan: Option<&ContentPlan>) -> RowDetail {
    if !checked {
        return RowDetail::Unselected;
    }
    let Some(plan) = plan else {
        return RowDetail::Checking;
    };
    if let Some((_, version, _)) = plan.installs().find(|(item, ..)| *item == project) {
        return RowDetail::Version(version.to_owned());
    }
    if plan.enables().any(|(item, _)| item == project) {
        return RowDetail::Enable;
    }
    if plan.satisfied().any(|(item, _)| item == project) {
        return RowDetail::Installed;
    }
    plan.unresolved()
        .iter()
        .find(|item| item.project.as_ref() == Some(project))
        .map_or(RowDetail::Installed, |item| {
            RowDetail::Unresolved(item.reason)
        })
}
