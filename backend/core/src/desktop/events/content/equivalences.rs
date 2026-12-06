// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};

use axlauncher_content_index::{ContentIndex, IndexError};
use axlauncher_content_names::NameIndex;
use axlauncher_storage::DataDir;

use super::ProjectRef;

pub(super) fn project_pairs(data: &DataDir) -> Result<Vec<(ProjectRef, ProjectRef)>, IndexError> {
    let mut pairs = ContentIndex::new(data).session()?.learned_equivalences()?;
    match NameIndex::embedded(data) {
        Ok(names) => pairs.extend(
            names
                .pairs()
                .map(|(left, right)| (left.clone(), right.clone())),
        ),
        Err(error) => tracing::warn!(%error, "could not read content name pairs"),
    }
    Ok(unambiguous_pairs(pairs))
}

fn unambiguous_pairs(pairs: Vec<(ProjectRef, ProjectRef)>) -> Vec<(ProjectRef, ProjectRef)> {
    let pairs: BTreeSet<_> = pairs.into_iter().collect();
    let mut uses = BTreeMap::new();
    for (left, right) in &pairs {
        *uses.entry(left).or_insert(0usize) += 1;
        *uses.entry(right).or_insert(0usize) += 1;
    }
    pairs
        .iter()
        .filter(|(left, right)| uses.get(left) == Some(&1) && uses.get(right) == Some(&1))
        .cloned()
        .collect()
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/core/src/desktop/events/content/equivalences.rs"]
mod tests;
