// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};

use axlauncher_content_names::NameIndex;
use axlauncher_domain::content::ProjectRef;

pub(in crate::desktop) type ProjectPair = (ProjectRef, ProjectRef);

pub(in crate::desktop) fn project_pairs() -> Vec<ProjectPair> {
    match axlauncher_content_names::embedded() {
        Ok(names) => confirmed_pairs(Some(&names)),
        Err(error) => {
            tracing::warn!(%error, "could not read content name pairs");
            Vec::new()
        }
    }
}

/// Project identity comes from curated links. File digests only identify artifacts.
pub(super) fn confirmed_pairs(names: Option<&NameIndex>) -> Vec<ProjectPair> {
    let pairs = names
        .into_iter()
        .flat_map(NameIndex::pairs)
        .map(|(left, right)| (left.clone(), right.clone()))
        .collect();
    unambiguous_pairs(pairs)
}

fn unambiguous_pairs(pairs: Vec<ProjectPair>) -> Vec<ProjectPair> {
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
#[path = "../../../../../tests/backend/core/src/desktop/content_catalog/equivalences.rs"]
mod tests;
