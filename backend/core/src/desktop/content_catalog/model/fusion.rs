// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    cmp::Reverse,
    collections::{BTreeMap, VecDeque},
};

use super::{PairMap, ProjectSummary, SourceRef};

pub(super) struct RankedWindow {
    pub source: usize,
    pub offset: usize,
    pub items: Vec<ProjectSummary>,
}

const RRF_CONSTANT: f64 = 60.0;

struct Scored {
    score: f64,
    first: (usize, usize),
    project: ProjectSummary,
}

/// Fuses ranked lists, with list zero reserved for local name matches.
pub(super) fn rrf_window(
    lists: impl IntoIterator<Item = RankedWindow>,
    pairs: &PairMap,
) -> Vec<ProjectSummary> {
    let mut fused: BTreeMap<SourceRef, Scored> = BTreeMap::new();
    for list in lists {
        score_list(&mut fused, pairs, list);
    }
    let mut items: Vec<_> = fused.into_values().collect();
    items.sort_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.first.cmp(&right.first))
            .then_with(|| left.project.id.cmp(&right.project.id))
    });
    items.into_iter().map(|row| row.project).collect()
}

fn score_list(fused: &mut BTreeMap<SourceRef, Scored>, pairs: &PairMap, list: RankedWindow) {
    let mut voted = std::collections::BTreeSet::new();
    for (index, project) in list.items.into_iter().enumerate() {
        let identity = pairs.identity(&project.source_ref()).clone();
        if !voted.insert(identity.clone()) {
            continue;
        }
        let rank = list.offset + index + 1;
        let first = (rank, list.source);
        let score = 1.0 / (RRF_CONSTANT + rank as f64);
        let Some(row) = fused.get_mut(&identity) else {
            fused.insert(
                identity,
                Scored {
                    score,
                    first,
                    project,
                },
            );
            continue;
        };
        row.score += score;
        if first < row.first {
            row.first = first;
            row.project = project;
        }
    }
}

pub(in crate::desktop::content_catalog) enum Take<T> {
    Item(Box<ProjectSummary>),
    Refill(Vec<T>),
    Done,
}

pub(super) fn kway_take<T>(
    queues: &mut [VecDeque<ProjectSummary>],
    live: impl IntoIterator<Item = T>,
    index: impl Fn(&T) -> usize,
) -> Take<T> {
    let empty: Vec<_> = live
        .into_iter()
        .filter(|pending| queues[index(pending) + 1].is_empty())
        .collect();
    if !empty.is_empty() {
        return Take::Refill(empty);
    }
    let largest = queues
        .iter()
        .enumerate()
        .filter_map(|(index, queue)| {
            Some((queue.front()?.downloads.unwrap_or_default(), Reverse(index)))
        })
        .max();
    largest
        .and_then(|(_, Reverse(index))| queues[index].pop_front())
        .map_or(Take::Done, |item| Take::Item(Box::new(item)))
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/core/src/desktop/content_catalog/model/fusion.rs"]
mod tests;
