// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use axlauncher_content_index::ContentIndex;
use tokio::time::Instant;

use super::super::identity::accept_hash_pairs;
use super::{DataRoot, HashCandidates, PairMap, ProjectPair, Provider, SourceFetch, SourceRef};

pub(super) async fn hash_pairs(
    mut candidates: HashCandidates,
    known: &PairMap,
    fetch: &impl SourceFetch,
    deadline: Instant,
) -> Vec<ProjectPair> {
    candidates.retain(|(id, _)| {
        known
            .counterpart(&SourceRef(Provider::CurseForge, id.clone()))
            .is_none()
    });
    let hashes: BTreeSet<_> = candidates
        .iter()
        .flat_map(|(_, hashes)| hashes.iter().cloned())
        .collect();
    if hashes.is_empty() {
        return Vec::new();
    }
    let hashes: Vec<_> = hashes.into_iter().collect();
    match tokio::time::timeout_at(deadline, fetch.hash_matches(&hashes)).await {
        Ok(Ok(matches)) => accept_hash_pairs(&candidates, &matches, known),
        Ok(Err(error)) => {
            tracing::debug!(%error, "could not match catalog file hashes");
            Vec::new()
        }
        Err(error) => {
            tracing::debug!(%error, "catalog file hash lookup timed out");
            Vec::new()
        }
    }
}

pub(super) async fn persist_pairs(paths: DataRoot, learned: Vec<ProjectPair>) {
    let result = tokio::task::spawn_blocking(move || {
        ContentIndex::new(&paths.0)
            .session()?
            .record_equivalences(&learned)
    })
    .await;
    match result {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => tracing::warn!(%error, "could not persist catalog project pairs"),
        Err(error) => tracing::warn!(%error, "catalog project pair write was interrupted"),
    }
}
